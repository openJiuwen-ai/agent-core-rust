//! `SqliteSessionStore` — the sqlite-backed [`SessionStore`], split out of
//! `store.rs` so it can leave the graph with the `store-sqlite` knife (§4.4).
//!
//! `store.rs` keeps the trait, the shared commit/fence helpers, and the
//! `InMemorySessionStore` (the injected/default path). This file is the
//! *backend*: it holds one `rusqlite::Connection` and implements the same
//! contract on it. Nothing here is referenced by `store.rs` — the two types
//! stand beside each other, and `ruqlite` is the only thing tying this file to
//! the `store-sqlite` feature.
//!
//! The 205-line body is a byte-for-byte move (2026-10-13, P2): the only edits
//! are the shared helpers now being `pub(super)` in `store.rs` and the
//! `use` lines below.

use super::{
    lease::{self, WorkerLease},
    store::{check_fence, conflict, storage, validate, SessionStore},
    *,
};
use rusqlite::{params, OptionalExtension};
use std::sync::Mutex;

pub struct SqliteSessionStore(Mutex<rusqlite::Connection>);
impl SqliteSessionStore {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let conn = rusqlite::Connection::open(path).map_err(|_| storage())?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|_| storage())?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
            CREATE TABLE IF NOT EXISTS coding_sessions(session_id TEXT PRIMARY KEY, revision INTEGER NOT NULL, snapshot TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS coding_run_history(identity TEXT PRIMARY KEY, snapshot TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS coding_worker_leases(session_id TEXT PRIMARY KEY, worker_id TEXT NOT NULL, generation INTEGER NOT NULL, expires_at_ms INTEGER NOT NULL);")
            .map_err(|_| storage())?;
        Ok(Self(Mutex::new(conn)))
    }

    /// 收尾上一个进程遗留的 `Queued` / `Running` 快照，返回收尾条数。
    ///
    /// 进程被 kill 或重启后，`coding_sessions` 里仍留着上一次执行写入的
    /// `Queued` / `Running` 快照，但执行体已经随进程消失，没有任何代码会再推进
    /// 它们。留着会让会话列表永远显示进行中，并且挡住同一会话的新任务
    /// （`run.start` 报 `session already has an active or unverified run`）。
    /// 这两种状态没有恢复路径，中断是既成事实，统一收成 `Failed`。
    ///
    /// `WaitingInput` 不在此列：它在等用户输入，重启后由交互回复继续推进，是
    /// 可恢复状态（e2e 的「重启后继续批准」用例依赖这一点）。
    ///
    /// 由进程启动流程调用。前提是「打开数据目录的那一刻，上一个进程已经死了」：
    /// 调用点必须保证本进程还没有绑定任何 run，且没有第二个活进程共用这个
    /// 数据目录——否则会把别人正在跑的轮次判死。
    pub fn fail_interrupted(&self) -> Result<usize> {
        let mut conn = self.0.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        let mut interrupted = vec![];
        {
            let mut statement = tx
                .prepare("SELECT snapshot FROM coding_sessions")
                .map_err(|_| storage())?;
            let rows = statement
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|_| storage())?;
            for row in rows {
                let snapshot = row.map_err(|_| storage())?;
                let snapshot = serde_json::from_str::<ExecutionSnapshot>(&snapshot)
                    .map_err(|_| storage())?
                    .upgrade_schema()?;
                if matches!(snapshot.state, RunState::Queued | RunState::Running) {
                    interrupted.push(snapshot);
                }
            }
        }
        for snapshot in &mut interrupted {
            let expected = snapshot.revision;
            // 进程消失时可能正等着模型或跑着工具，`react.output` 里留着的是最后
            // 一条进度行（团队模式是「team-builder 正在调用 shell」）。只改状态
            // 不改它，界面会把这句进度行当成失败原因显示出来——读起来像那一步
            // 失败了，实际是进程退出。把进度行挪进中断说明里，两种事实都留下。
            let last_step = snapshot
                .react
                .as_ref()
                .and_then(|position| position.output.as_ref())
                .and_then(|output| output.as_str())
                .map(str::trim)
                .filter(|step| !step.is_empty())
                .map(str::to_owned);
            let message = match last_step {
                Some(step) => format!("swarm-server 进程退出，本轮被中断（最后状态：{step}）"),
                None => "swarm-server 进程退出，本轮被中断".to_owned(),
            };
            snapshot.state = RunState::Failed;
            snapshot.revision = expected + 1;
            let mut react = snapshot.react.take().unwrap_or_default();
            react.output = Some(serde_json::Value::String(message));
            snapshot.react = Some(react);
            sqlite_commit(&tx, snapshot, expected)?;
        }
        tx.commit().map_err(|_| storage())?;
        Ok(interrupted.len())
    }
}
fn sqlite_lease(conn: &rusqlite::Connection, session: &str) -> Result<Option<WorkerLease>> {
    conn.query_row(
        "SELECT worker_id,generation,expires_at_ms FROM coding_worker_leases WHERE session_id=?1",
        [session],
        |r| {
            Ok(WorkerLease {
                session_id: session.into(),
                worker_id: r.get(0)?,
                generation: r.get(1)?,
                expires_at_ms: r.get(2)?,
            })
        },
    )
    .optional()
    .map_err(|_| storage())
}
fn sqlite_save_lease(conn: &rusqlite::Connection, token: &WorkerLease) -> Result<()> {
    conn.execute("INSERT INTO coding_worker_leases VALUES (?1,?2,?3,?4)
        ON CONFLICT(session_id) DO UPDATE SET worker_id=excluded.worker_id,generation=excluded.generation,expires_at_ms=excluded.expires_at_ms",
        params![token.session_id,token.worker_id,token.generation,token.expires_at_ms]).map_err(|_| storage())?;
    Ok(())
}
fn sqlite_commit(
    conn: &rusqlite::Connection,
    snapshot: &ExecutionSnapshot,
    expected: u64,
) -> Result<()> {
    validate(snapshot, expected)?;
    let json = serde_json::to_string(snapshot).map_err(|_| storage())?;
    let previous: Option<String> = conn
        .query_row(
            "SELECT snapshot FROM coding_sessions WHERE session_id=?1 AND revision=?2",
            params![snapshot.identity.session_id, expected],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| storage())?;
    if let Some(previous) = previous {
        let old: ExecutionSnapshot = serde_json::from_str(&previous).map_err(|_| storage())?;
        if old.identity != snapshot.identity {
            conn.execute(
                "INSERT OR IGNORE INTO coding_run_history VALUES (?1,?2)",
                params![serde_json::to_string(&old.identity).unwrap(), previous],
            )
            .map_err(|_| storage())?;
        }
    }
    let n = if expected == 0 {
        conn.execute("INSERT OR IGNORE INTO coding_sessions VALUES (?1,?2,?3)", params![snapshot.identity.session_id, snapshot.revision, json])
    } else {
        conn.execute("UPDATE coding_sessions SET revision=?2,snapshot=?3 WHERE session_id=?1 AND revision=?4", params![snapshot.identity.session_id, snapshot.revision, json, expected])
    }.map_err(|_| storage())?;
    if n != 1 {
        return Err(conflict());
    }
    Ok(())
}
impl SessionStore for SqliteSessionStore {
    fn load_run(&self, identity: &RunIdentity) -> Result<Option<ExecutionSnapshot>> {
        // Both current and archive are read under the same connection lock so
        // a concurrent start cannot move the run between these two reads.
        let conn = self.0.lock().map_err(|_| storage())?;
        let current: Option<String> = conn
            .query_row(
                "SELECT snapshot FROM coding_sessions WHERE session_id=?1",
                [&identity.session_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        if let Some(current) = current {
            let s: ExecutionSnapshot = serde_json::from_str(&current).map_err(|_| storage())?;
            let s = s.upgrade_schema()?;
            if s.identity == *identity {
                return Ok(Some(s));
            }
        }
        let archived: Option<String> = conn
            .query_row(
                "SELECT snapshot FROM coding_run_history WHERE identity=?1",
                [serde_json::to_string(identity).unwrap()],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        archived
            .map(|s| {
                serde_json::from_str::<ExecutionSnapshot>(&s)
                    .map_err(|_| storage())?
                    .upgrade_schema()
            })
            .transpose()
    }
    fn load(&self, session: &str) -> Result<Option<ExecutionSnapshot>> {
        let conn = self.0.lock().map_err(|_| storage())?;
        let json: Option<String> = conn
            .query_row(
                "SELECT snapshot FROM coding_sessions WHERE session_id=?1",
                [session],
                |r| r.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        let snapshot: Option<ExecutionSnapshot> = json
            .map(|s| serde_json::from_str(&s).map_err(|_| storage()))
            .transpose()?;
        snapshot.map(ExecutionSnapshot::upgrade_schema).transpose()
    }
    fn load_revision(&self, session: &str) -> Result<Option<u64>> {
        let conn = self.0.lock().map_err(|_| storage())?;
        conn.query_row(
            "SELECT revision FROM coding_sessions WHERE session_id=?1",
            [session],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| storage())
    }
    fn commit(&self, snapshot: &ExecutionSnapshot, expected: u64) -> Result<()> {
        let mut conn = self.0.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        if sqlite_lease(&tx, &snapshot.identity.session_id)?.is_some() {
            return Err(lease::lease_conflict());
        }
        sqlite_commit(&tx, snapshot, expected)?;
        tx.commit().map_err(|_| storage())
    }
    fn acquire_lease(
        &self,
        session: &str,
        worker: &str,
        now: u64,
        ttl: u64,
    ) -> Result<WorkerLease> {
        let mut conn = self.0.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        let next = lease::next_lease(
            sqlite_lease(&tx, session)?.as_ref(),
            session,
            worker,
            now,
            ttl,
        )?;
        sqlite_save_lease(&tx, &next)?;
        tx.commit().map_err(|_| storage())?;
        Ok(next)
    }
    fn renew_lease(&self, token: &WorkerLease, now: u64, ttl: u64) -> Result<WorkerLease> {
        let expires = lease::expiration(now, ttl)?;
        let mut conn = self.0.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        let current = sqlite_lease(&tx, &token.session_id)?;
        check_fence(current.as_ref(), token, &token.session_id, now)?;
        let mut renewed = current.unwrap();
        renewed.expires_at_ms = renewed.expires_at_ms.max(expires);
        sqlite_save_lease(&tx, &renewed)?;
        tx.commit().map_err(|_| storage())?;
        Ok(renewed)
    }
    fn release_lease(&self, token: &WorkerLease) -> Result<()> {
        let conn = self.0.lock().map_err(|_| storage())?;
        let n = conn.execute("UPDATE coding_worker_leases SET expires_at_ms=0 WHERE session_id=?1 AND worker_id=?2 AND generation=?3",
            params![token.session_id, token.worker_id, token.generation]).map_err(|_| storage())?;
        if n != 1 {
            return Err(lease::lease_conflict());
        }
        Ok(())
    }
    fn commit_with_lease(
        &self,
        snapshot: &ExecutionSnapshot,
        expected: u64,
        token: &WorkerLease,
        now: u64,
    ) -> Result<()> {
        let mut conn = self.0.lock().map_err(|_| storage())?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|_| storage())?;
        check_fence(
            sqlite_lease(&tx, &token.session_id)?.as_ref(),
            token,
            &snapshot.identity.session_id,
            now,
        )?;
        sqlite_commit(&tx, snapshot, expected)?;
        tx.commit().map_err(|_| storage())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp(std::path::PathBuf);
    impl Temp {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "store-sqlite-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn context(root: &std::path::Path, session: &str) -> ToolExecutionContext {
        ToolExecutionContext {
            identity: RunIdentity {
                session_id: session.into(),
                run_id: format!("run-{session}"),
                agent_id: "a".into(),
                parent_run_id: None,
            },
            workspace: WorkspaceBinding {
                backend: ExecutionBackend::LocalControlled,
                project_id: "p".into(),
                repo_id: None,
                worktree_id: None,
                root: root.to_path_buf(),
                cwd: root.to_path_buf(),
                data_dir: root.join("data"),
                temp_dir: root.join("temp"),
                branch: None,
            },
            allowed_tools: BTreeSet::new(),
            deadline: None,
            cancel: Cancellation::default(),
            events: None,
        }
    }

    fn seeded(store: &SqliteSessionStore, ctx: &ToolExecutionContext, state: RunState) {
        let mut snapshot = ExecutionSnapshot::new(ctx, vec![]);
        snapshot.state = state;
        snapshot.revision = 1;
        store.commit(&snapshot, 0).unwrap();
    }

    #[test]
    fn startup_fails_runs_left_behind_by_a_previous_process() {
        // 进程重启后，`coding_sessions` 里残留的 Running/Queued 快照没有任何执行体
        // 会再推进它们。不收尾的话，页面会按 state 永远显示「进行中」，同一会话的
        // 新任务也会被 "session already has an active or unverified run" 挡住。
        let temp = Temp::new("interrupted");
        let store = SqliteSessionStore::open(temp.0.join("runtime.sqlite")).unwrap();
        for (session, state) in [
            ("s-running", RunState::Running),
            ("s-queued", RunState::Queued),
            ("s-waiting", RunState::WaitingInput),
            ("s-done", RunState::Completed),
            ("s-cancelled", RunState::Cancelled),
        ] {
            seeded(&store, &context(&temp.0, session), state);
        }

        assert_eq!(store.fail_interrupted().unwrap(), 2);
        assert_eq!(store.fail_interrupted().unwrap(), 0);

        for session in ["s-running", "s-queued"] {
            let snapshot = store.load(session).unwrap().unwrap();
            assert_eq!(snapshot.state, RunState::Failed, "{session}");
            assert_eq!(snapshot.revision, 2, "{session}");
        }
        // 等待输入是重启后可恢复的状态（由用户回复继续推进），不能被启动收尾判死。
        let waiting = store.load("s-waiting").unwrap().unwrap();
        assert_eq!(waiting.state, RunState::WaitingInput);
        assert_eq!(waiting.revision, 1);
        // 终态已经收尾过，不该被改写；再跑一次也必须幂等。
        assert_eq!(
            store.load("s-done").unwrap().unwrap().state,
            RunState::Completed
        );
        assert_eq!(
            store.load("s-cancelled").unwrap().unwrap().state,
            RunState::Cancelled
        );
    }

    #[test]
    fn an_interrupted_run_explains_the_process_exit_instead_of_replaying_its_last_step() {
        // `react.output` 里留着的是最后一条进度行（团队模式是「team-builder 正在
        // 调用 shell」）。只改状态不改它，界面就会把这句进度行当成失败原因显示，
        // 读起来像那一步失败了。
        let temp = Temp::new("interrupted-output");
        let store = SqliteSessionStore::open(temp.0.join("runtime.sqlite")).unwrap();
        let mut snapshot = ExecutionSnapshot::new(&context(&temp.0, "s-team"), vec![]);
        snapshot.state = RunState::Running;
        snapshot.revision = 1;
        snapshot.react = Some(ReactPosition {
            output: Some(serde_json::json!("team-builder 正在调用 shell")),
            ..Default::default()
        });
        store.commit(&snapshot, 0).unwrap();

        assert_eq!(store.fail_interrupted().unwrap(), 1);
        let interrupted = store.load("s-team").unwrap().unwrap();
        assert_eq!(interrupted.state, RunState::Failed);
        let output = interrupted
            .react
            .as_ref()
            .and_then(|position| position.output.as_ref())
            .and_then(|output| output.as_str())
            .expect("中断说明");
        assert!(output.contains("进程退出"), "{output}");
        assert!(
            output.contains("team-builder 正在调用 shell"),
            "最后的进度行要留在说明里：{output}"
        );
    }
}
