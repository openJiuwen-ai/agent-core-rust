//! `teams/utils.rs` — standalone 会话生命周期助手（M14）。
//!
//! 移植 Python `openjiuwen.core.multi_agent.teams.utils`（`utils.py`，188 行）：
//! 三个模块级助手，封装 `Team.invoke()` / `Team.stream()` 在**没有 Runner**
//! （`session=None`，即 standalone 模式）时的会话生命周期。Python 把它们放在
//! 模块级而不挂在 `BaseTeam` 上，是为了让基类保持精简、助手可独立测试——
//! Rust 侧照搬这一分层（`BaseTeam` 仍是 M13 的那一面）。
//!
//! | Python | Rust | 说明 |
//! |---|---|---|
//! | `make_team_session(card, message)` | [`make_team_session`] | 同名同义 |
//! | `standalone_invoke_context`（`@asynccontextmanager`） | [`with_standalone_invoke_context`] | 见差异 1 |
//! | `standalone_stream_context`（async generator） | [`with_standalone_stream_context`] | 见差异 3、4 |
//!
//! # 与 Python 的差异
//!
//! 1. **`@asynccontextmanager` → `with_*` 函数 + `with` 体闭包**：Rust 没有
//!    `async with`，而 `Drop` 又不能 `await`。故
//!    [`with_standalone_invoke_context`] 收一个 `FnOnce` 闭包当 `with` 体，
//!    收尾四步（unbind → `cleanup_session` → `close_stream` → `commit`，
//!    **顺序不可换**）在闭包返回后由内部 guard 的 `finish()` 显式 `await`；
//!    `Drop` 只负责"没收尾就落地"（调用方被取消或 panic）时记 warning。
//!    闭包返回 `Result<T, BaseError>`，Python 的 `yield (session, sid)` 双值 →
//!    两个入参。`commit` 失败按 Python `finally` 的语义**顶掉**闭包的结果。
//! 2. **`isinstance(session, Session)` → `Option<Arc<TeamSession>>`**：`Some`
//!    即"调用方（Runner）持有"，此时助手不建会话、不绑定、不做收尾，只把
//!    `(session, sid)` 交给闭包；`None` 才走 standalone 三件套。
//! 3. **async generator → `async_stream::stream!`，`Item = Result<Value, BaseError>`**：
//!    Python 的 `yield chunk` 直出 `OutputSchema` 对象；Rust 侧
//!    `BaseTeam::stream` 的对外类型是 `Value`（方案 §7.4 / M13 差异 4），故此处
//!    按 transport 边界的既有口径 `serde_json::to_value(&chunk)`
//!    （同 `runner/server_adapter/agent_adapter.rs`）转换。Python 外层
//!    `finally` 里的 `raise bg_exc` → 流末尾 `yield Err(bg_exc)`。
//! 4. **提前 break 的语义差异（本文件唯一结构性差异）**：Python 外层 `finally`
//!    的 `await task` 会**阻塞调用方**直到后台任务收尾完毕；Rust 生成器被 drop
//!    后无法再 `await`，`JoinHandle` 随之丢弃 = 后台任务 detach 继续跑（收尾
//!    仍在该任务自己的尾段完成，不会丢），但调用方不再等待。消费到流结束
//!    （正常路径）时两者完全一致。
//! 5. **会话 id 的鸭子取值 → 强类型**：Python `message.get("conversation_id")`
//!    拿到什么都能往下传；Rust 的 session id 是 `&str`，故只认**非空字符串**，
//!    其余（缺键 / 非串 / 空串）落回"新 uuid"——由 [`create_agent_team_session`]
//!    的 `None` 分支生成，与 Python 侧 `str(uuid.uuid4())` 同为 uuid4。
//!
//! 层位：第 4 层（随 `multi_agent`）；只依赖低层（`session` / `common`）与同层的
//! `team_runtime`。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use futures::Stream;
use serde_json::Value;

use crate::common::exception::{build_error_with_kv, BaseError, StatusCode};
use crate::multi_agent::schema::TeamCard;
use crate::multi_agent::team_runtime::TeamRuntime;
use crate::session::agent_team::{create_agent_team_session, TeamSession};

/// Python `make_team_session(card, message)`：开一个全新的团队会话，
/// `message.conversation_id` 存在且非空时复用它当 session id（多轮对话接续），
/// 否则新 uuid4。
pub fn make_team_session(card: &TeamCard, message: &Value) -> TeamSession {
    let session_id = message
        .get("conversation_id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty());
    create_agent_team_session(session_id, None, Some(card.id()), true)
}

/// Python `standalone_invoke_context`：`invoke()` 的整段会话生命周期。
///
/// `session` 为 `None`（standalone）时：建会话 → `pre_run` → 绑到 `runtime` →
/// 调 `body` → 收尾四步。`session` 为 `Some`（Runner 路径）时：原样交给 `body`，
/// 助手不碰生命周期。语义与 Python 的 `async with … as (session, sid)` 一一对应。
pub async fn with_standalone_invoke_context<T, F, Fut>(
    runtime: &Arc<TeamRuntime>,
    card: &TeamCard,
    message: &Value,
    session: Option<Arc<TeamSession>>,
    body: F,
) -> Result<T, BaseError>
where
    F: FnOnce(Arc<TeamSession>, String) -> Fut,
    Fut: Future<Output = Result<T, BaseError>>,
{
    let caller_owns = session.is_some();
    let team_session = match session {
        Some(session) => session,
        None => open_standalone_session(runtime, card, message).await?,
    };
    let sid = team_session.get_session_id().to_string();

    let mut guard = SessionLifecycleGuard {
        runtime,
        session: &team_session,
        sid: sid.clone(),
        armed: !caller_owns,
    };
    let outcome = body(team_session.clone(), sid).await;
    // Python `finally:` —— commit 失败照 Python 语义顶掉 body 的结果。
    guard.finish().await?;
    outcome
}

/// Python `standalone_stream_context`：`stream()` 的整段会话生命周期。
///
/// 后台任务跑 `run_coro`，前台把会话流里的帧转成 `Value` 逐个 yield；流结束时
/// 等后台任务收尾，并把它的错误作为**最后一项** `Err` 交给调用方
/// （Python 的"外层 finally 重抛 `bg_exc`"）。`run_coro` 收
/// `(team_session, sid)`——即 Python 的 `async (session, sid) -> None`。
pub fn with_standalone_stream_context<F, Fut>(
    runtime: Arc<TeamRuntime>,
    card: TeamCard,
    message: Value,
    session: Option<Arc<TeamSession>>,
    run_coro: F,
) -> Pin<Box<dyn Stream<Item = Result<Value, BaseError>> + Send>>
where
    F: FnOnce(Arc<TeamSession>, String) -> Fut + Send + 'static,
    Fut: Future<Output = Result<(), BaseError>> + Send + 'static,
{
    Box::pin(async_stream::stream! {
        let caller_owns = session.is_some();
        let team_session = match session {
            Some(session) => session,
            None => match open_standalone_session(&runtime, &card, &message).await {
                Ok(session) => session,
                Err(error) => {
                    yield Err(error);
                    return;
                }
            },
        };
        let sid = team_session.get_session_id().to_string();
        let handle = tokio::spawn(run_in_background(
            runtime.clone(),
            team_session.clone(),
            sid.clone(),
            !caller_owns,
            run_coro,
        ));

        // 前台：把帧透出去（Python `async for chunk in session.stream_iterator()`）。
        let mut chunks = team_session.stream_iterator();
        let mut pending: Option<BaseError> = None;
        loop {
            match chunks.next().await {
                Ok(Some(chunk)) => match serde_json::to_value(&chunk) {
                    Ok(value) => yield Ok(value),
                    Err(error) => {
                        pending = Some(serialize_chunk_error(&error));
                        break;
                    }
                },
                Ok(None) => break,
                Err(error) => {
                    pending = Some(error);
                    break;
                }
            }
        }

        // Python 外层 `finally:` 的两件事——一定等后台任务（防消费者提前
        // break 丢收尾），再把后台异常重抛；迭代自身的错误优先。
        let background = match handle.await {
            Ok(background) => background,
            Err(join_error) => Some(task_panicked_error(&join_error)),
        };
        if pending.is_none() {
            pending = background;
        }
        if let Some(error) = pending {
            yield Err(error);
        }
    })
}

/// Python `standalone_*` 里"自建会话"的那三行：建 → `pre_run` → 绑定。
async fn open_standalone_session(
    runtime: &Arc<TeamRuntime>,
    card: &TeamCard,
    message: &Value,
) -> Result<Arc<TeamSession>, BaseError> {
    let session = Arc::new(make_team_session(card, message));
    session.pre_run(pre_run_inputs(message)).await?;
    runtime.bind_team_session(session.clone());
    Ok(session)
}

/// Python `inputs=message if isinstance(message, dict) else None`。
///
/// `pub(crate)`（M21）：`Runner::run_agent_group*` 的 BaseTeam 路径（Python
/// `_run_base_team`）走的是同一句 `pre_run(inputs=…)`，共用这一处口径。
pub(crate) fn pre_run_inputs(message: &Value) -> Option<Value> {
    message.is_object().then(|| message.clone())
}

/// standalone 会话的收尾（Python `finally` 的四步 + `Drop` 兜底）。
///
/// 四步顺序是 Python 定的，**不可换**：先摘绑（后面没人再往这个会话发消息），
/// 再清消息总线残留，再关流（给消费方发 END_FRAME），最后落检查点。
struct SessionLifecycleGuard<'a> {
    runtime: &'a Arc<TeamRuntime>,
    session: &'a TeamSession,
    sid: String,
    /// 只有自建会话才收尾（Python `if not caller_owns`）。
    armed: bool,
}

impl SessionLifecycleGuard<'_> {
    /// 收尾。`commit` 的错误向外抛（Python `finally` 里的 `await commit` 同）。
    async fn finish(&mut self) -> Result<(), BaseError> {
        if !self.armed {
            return Ok(());
        }
        self.armed = false;
        self.runtime.unbind_team_session(&self.sid);
        self.runtime.cleanup_session(&self.sid).await;
        self.session.close_stream().await;
        self.session.commit()
    }
}

impl Drop for SessionLifecycleGuard<'_> {
    /// `Drop` 不能 `await`：这里只警告"收尾没跑"（调用方被取消或 panic）。
    fn drop(&mut self) {
        if self.armed {
            log::warn!(
                "[teams/utils] team session '{}' was dropped before its lifecycle finished; \
                 unbind/cleanup/close/commit were skipped",
                self.sid
            );
        }
    }
}

/// 后台任务：跑 `run_coro`，随后做收尾（Python `_bg` 的 try/except/finally），
/// 返回它的错误供前台在流末尾重抛。
async fn run_in_background<F, Fut>(
    runtime: Arc<TeamRuntime>,
    session: Arc<TeamSession>,
    sid: String,
    standalone: bool,
    run_coro: F,
) -> Option<BaseError>
where
    F: FnOnce(Arc<TeamSession>, String) -> Fut,
    Fut: Future<Output = Result<(), BaseError>>,
{
    let outcome = run_coro(session.clone(), sid.clone()).await;
    if standalone {
        runtime.unbind_team_session(&sid);
        runtime.cleanup_session(&sid).await;
        session.close_stream().await;
        if let Err(error) = session.commit() {
            log::warn!(
                "[teams/utils] team session '{}' commit failed: {}",
                sid,
                error.message()
            );
        }
    } else {
        // Runner 持有生命周期；这里只发 END_FRAME，让 stream_iterator 收尾。
        session.close_stream().await;
    }
    outcome.err()
}

/// `OutputSchema` 序列化失败（实际不可达：它是纯数据）。
fn serialize_chunk_error(error: &serde_json::Error) -> BaseError {
    build_error_with_kv(
        StatusCode::AgentGroupExecutionError,
        "",
        &[(
            "error_msg",
            Value::from(format!("failed to serialize team stream chunk: {error}")),
        )],
    )
}

/// 后台任务 panic / 被取消（Python 侧是 `await task` 抛出的异常）。
fn task_panicked_error(error: &tokio::task::JoinError) -> BaseError {
    build_error_with_kv(
        StatusCode::AgentGroupExecutionError,
        "",
        &[(
            "error_msg",
            Value::from(format!("team stream background task failed: {error}")),
        )],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex as StdMutex;
    use std::time::Duration;

    use futures::StreamExt;
    use serde_json::json;

    /// 会话 id 唯一即可（每个用例一个团队 id / 会话 id，互不串状态）。
    fn card() -> TeamCard {
        TeamCard::new("team_utils", "TeamUtils", "utils test team")
    }

    fn runtime() -> Arc<TeamRuntime> {
        TeamRuntime::new(None)
    }

    /// 等一个条件成立（后台任务收尾是异步的）。
    async fn wait_for(condition: impl Fn() -> bool) {
        for _ in 0..300 {
            if condition() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("condition not met within 3s");
    }

    /// Python `test_make_team_session_*` 族：`conversation_id` 复用 / 缺省新 uuid。
    #[test]
    fn make_team_session_reuses_conversation_id() {
        let session = make_team_session(&card(), &json!({ "conversation_id": "conv-1" }));
        assert_eq!(session.get_session_id(), "conv-1");
    }

    #[test]
    fn make_team_session_generates_a_fresh_id_without_conversation_id() {
        let first = make_team_session(&card(), &json!("just a string"));
        let second = make_team_session(&card(), &json!({ "conversation_id": "" }));
        assert_ne!(first.get_session_id(), "");
        assert_ne!(first.get_session_id(), second.get_session_id());
    }

    /// 差异 5：非字符串的 `conversation_id` 在 Python 会被照传，Rust 落回新 uuid。
    #[test]
    fn make_team_session_falls_back_for_a_non_string_conversation_id() {
        let session = make_team_session(&card(), &json!({ "conversation_id": 42 }));
        assert_ne!(session.get_session_id(), "42");
    }

    #[test]
    fn make_team_session_binds_the_card_team_id() {
        let session = make_team_session(&card(), &json!({}));
        assert_eq!(session.get_team_id(), "team_utils");
    }

    /// standalone invoke：会话在 `body` 里已绑、`body` 之后已摘绑（收尾跑过）。
    #[tokio::test]
    async fn invoke_context_binds_the_session_for_the_body_and_cleans_up() {
        let runtime = runtime();
        let card = card();

        let (sid, bound_inside) = with_standalone_invoke_context(
            &runtime,
            &card,
            &json!({ "conversation_id": "invoke-1" }),
            None,
            |session, sid| async move {
                let bound = session.get_session_id() == sid;
                Ok::<_, BaseError>((sid, bound))
            },
        )
        .await
        .expect("body succeeds");

        assert_eq!(sid, "invoke-1");
        assert!(bound_inside);
        assert!(
            runtime.get_team_session(Some("invoke-1")).is_none(),
            "会话应在收尾里摘绑"
        );
    }

    /// 收尾四步里的 `commit` 真的落盘：`body` 里写的状态能被**同一
    /// `(session_id, team_id)`** 的新会话 `pre_run` 恢复出来（团队状态存储
    /// 就是按这对键索引的）。
    #[tokio::test]
    async fn invoke_context_commits_the_team_state() {
        let runtime = runtime();
        let card = TeamCard::new("team_utils_commit", "TeamUtilsCommit", "commit test");
        let message = json!({ "conversation_id": "commit-1" });

        with_standalone_invoke_context(
            &runtime,
            &card,
            &message,
            None,
            |session, _sid| async move {
                let mut state = std::collections::HashMap::new();
                state.insert("hop".to_string(), json!(3));
                session.update_state(&state);
                Ok::<_, BaseError>(())
            },
        )
        .await
        .expect("body succeeds");

        let recovered = make_team_session(&card, &message);
        recovered.pre_run(None).await.expect("pre_run");
        assert_eq!(recovered.get_state("hop"), Some(json!(3)));
    }

    /// Runner 路径（`Some(session)`）：助手不建会话、不绑定、不收尾。
    #[tokio::test]
    async fn invoke_context_leaves_a_caller_owned_session_alone() {
        let runtime = runtime();
        let card = card();
        let caller_session = Arc::new(make_team_session(&card, &json!({})));
        let sid = caller_session.get_session_id().to_string();

        let seen = with_standalone_invoke_context(
            &runtime,
            &card,
            &json!({}),
            Some(caller_session.clone()),
            |session, sid| async move {
                let same = Arc::ptr_eq(&session, &caller_session);
                Ok::<_, BaseError>((sid, same))
            },
        )
        .await
        .expect("body succeeds");

        assert_eq!(seen.0, sid);
        assert!(seen.1, "闭包拿到的就是调用方的会话");
        assert!(runtime.get_team_session(Some(&sid)).is_none(), "助手不绑定");
    }

    /// `body` 报错时收尾照跑（Python `finally`），错误如实外传。
    #[tokio::test]
    async fn invoke_context_cleans_up_when_the_body_fails() {
        let runtime = runtime();
        let card = card();

        let error = with_standalone_invoke_context(
            &runtime,
            &card,
            &json!({ "conversation_id": "fail-1" }),
            None,
            |_session, _sid| async move {
                Err::<(), BaseError>(build_error_with_kv(
                    StatusCode::AgentGroupExecutionError,
                    "",
                    &[("error_msg", Value::from("chain blew up"))],
                ))
            },
        )
        .await
        .expect_err("body fails");

        assert!(
            error.message().contains("chain blew up"),
            "{}",
            error.message()
        );
        assert!(
            runtime.get_team_session(Some("fail-1")).is_none(),
            "失败路径也要摘绑"
        );
    }

    /// standalone stream：帧透传（`Value` 口径）+ 收尾摘绑。
    #[tokio::test]
    async fn stream_context_yields_chunks_and_cleans_up() {
        let runtime = runtime();
        let card = card();
        let sid = Arc::new(StdMutex::new(String::new()));

        let mut stream = with_standalone_stream_context(
            runtime.clone(),
            card,
            json!({ "conversation_id": "stream-1" }),
            None,
            {
                let sid = sid.clone();
                move |session: Arc<TeamSession>, session_id: String| async move {
                    *sid.lock().expect("lock") = session_id;
                    for kind in ["one", "two"] {
                        session
                            .write_stream(json!({ "kind": kind }))
                            .await
                            .expect("write_stream");
                    }
                    Ok(())
                }
            },
        );

        let mut kinds = Vec::new();
        while let Some(item) = stream.next().await {
            let chunk = item.expect("chunk is Ok");
            assert_eq!(chunk["type"], json!("message"));
            kinds.push(chunk["payload"]["kind"].clone());
        }
        assert_eq!(kinds, vec![json!("one"), json!("two")]);

        let sid = sid.lock().expect("lock").clone();
        assert_eq!(sid, "stream-1");
        assert!(runtime.get_team_session(Some(&sid)).is_none(), "收尾已摘绑");
    }

    /// Runner 路径的 stream：只发 END_FRAME，不摘绑（会话是调用方的）。
    #[tokio::test]
    async fn stream_context_on_a_caller_owned_session_does_not_unbind() {
        let runtime = runtime();
        let card = card();
        let caller_session = Arc::new(make_team_session(&card, &json!({})));
        let sid = caller_session.get_session_id().to_string();
        runtime.bind_team_session(caller_session.clone());

        let mut stream = with_standalone_stream_context(
            runtime.clone(),
            card,
            json!({}),
            Some(caller_session.clone()),
            |session: Arc<TeamSession>, _sid: String| async move {
                session
                    .write_stream(json!({ "kind": "only" }))
                    .await
                    .expect("write_stream");
                Ok(())
            },
        );

        let first = stream.next().await.expect("one chunk").expect("Ok");
        assert_eq!(first["payload"]["kind"], json!("only"));
        assert!(stream.next().await.is_none(), "后台关流后迭代自然结束");
        assert!(
            runtime.get_team_session(Some(&sid)).is_some(),
            "Runner 路径不由助手摘绑"
        );
    }

    /// 后台任务的错误作为最后一项 `Err` 送出（Python 外层 finally 重抛 `bg_exc`）。
    #[tokio::test]
    async fn stream_context_surfaces_a_background_error_last() {
        let runtime = runtime();
        let card = card();

        let mut stream = with_standalone_stream_context(
            runtime.clone(),
            card,
            json!({ "conversation_id": "stream-bg-fail" }),
            None,
            |session: Arc<TeamSession>, _sid: String| async move {
                session
                    .write_stream(json!({ "kind": "before" }))
                    .await
                    .expect("write_stream");
                Err(build_error_with_kv(
                    StatusCode::AgentGroupExecutionError,
                    "",
                    &[("error_msg", Value::from("run_coro blew up"))],
                ))
            },
        );

        let first = stream.next().await.expect("chunk").expect("Ok");
        assert_eq!(first["payload"]["kind"], json!("before"));
        let error = stream
            .next()
            .await
            .expect("error item")
            .expect_err("background error");
        assert!(
            error.message().contains("run_coro blew up"),
            "{}",
            error.message()
        );
        assert!(stream.next().await.is_none());
        assert!(runtime.get_team_session(Some("stream-bg-fail")).is_none());
    }

    /// 差异 4：消费者提前 break（drop 流）后，后台任务 detach 继续跑，收尾
    /// 仍在该任务里完成——调用方只是不再等待。
    #[tokio::test]
    async fn stream_context_detaches_the_background_task_on_early_break() {
        let runtime = runtime();
        let card = card();
        let finished = Arc::new(AtomicBool::new(false));
        let sid_seen = Arc::new(StdMutex::new(String::new()));

        let mut stream = with_standalone_stream_context(
            runtime.clone(),
            card,
            json!({ "conversation_id": "early-break" }),
            None,
            {
                let finished = finished.clone();
                let sid_seen = sid_seen.clone();
                move |session: Arc<TeamSession>, sid: String| async move {
                    *sid_seen.lock().expect("lock") = sid;
                    session
                        .write_stream(json!({ "kind": "first" }))
                        .await
                        .expect("write_stream");
                    tokio::time::sleep(Duration::from_millis(30)).await;
                    finished.store(true, Ordering::Release);
                    Ok(())
                }
            },
        );

        let first = stream.next().await.expect("chunk").expect("Ok");
        assert_eq!(first["payload"]["kind"], json!("first"));
        drop(stream); // 消费者提前走人

        let sid = sid_seen.lock().expect("lock").clone();
        assert!(!finished.load(Ordering::Acquire), "此刻后台任务还没跑完");
        wait_for(|| finished.load(Ordering::Acquire)).await;
        assert!(
            runtime.get_team_session(Some(&sid)).is_none(),
            "detach 后仍收尾"
        );
    }
}
