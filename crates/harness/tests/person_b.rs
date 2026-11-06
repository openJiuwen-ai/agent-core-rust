//! Unix process-tree, file-lock, and POSIX shell coverage. The harness
//! backends these tests drive report Unsupported on Windows.
#![cfg(unix)]

use openjiuwen_harness::{
    runtime::*,
    services::git::*,
    services::lsp::*,
    services::project_rules::*,
    services::search::*,
    services::skills::{mcp::McpTool, SkillsService},
    services::workspace::*,
    services::worktree::*,
    tools::{artifact, files::*, process::*, CodingTool},
};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
struct Fixture {
    dir: PathBuf,
    ws: WorkspaceService,
    ctx: ToolExecutionContext,
    process: ProcessService,
}
impl Fixture {
    fn new(git: bool) -> Self {
        let dir = std::env::temp_dir().join(format!("person-b-{}", uuid::Uuid::new_v4()));
        for p in ["项目 space", "data", "temp", "trees"] {
            fs::create_dir_all(dir.join(p)).unwrap();
        }
        let root = dir.join("项目 space");
        if git {
            git_cmd(&root, &["init", "-q"]);
            git_cmd(&root, &["config", "user.email", "fixture@example.invalid"]);
            git_cmd(&root, &["config", "user.name", "fixture"]);
            fs::write(root.join("a.rs"), "fn main() {}\n").unwrap();
            git_cmd(&root, &["add", "a.rs"]);
            git_cmd(&root, &["commit", "-qm", "initial"]);
        }
        let ws = WorkspaceService::default();
        let b = ws
            .open(
                "project".into(),
                &root,
                &dir.join("data"),
                &dir.join("temp"),
                ExecutionBackend::LocalControlled,
            )
            .unwrap();
        let ctx = ToolExecutionContext {
            identity: RunIdentity {
                session_id: uuid::Uuid::new_v4().to_string(),
                run_id: uuid::Uuid::new_v4().to_string(),
                agent_id: "b".into(),
                parent_run_id: None,
            },
            workspace: b,
            allowed_tools: BTreeSet::from(
                [
                    "file_read",
                    "file_write",
                    "file_edit",
                    "shell",
                    "worktree_create",
                    "worktree_remove",
                ]
                .map(str::to_owned),
            ),
            deadline: None,
            cancel: Cancellation::default(),
            events: None,
        };
        ws.bind(
            &ctx.identity,
            ctx.workspace.clone(),
            vec![dir.join("trees")],
        )
        .unwrap();
        let process = ProcessService::new(ws.clone(), 3).unwrap();
        Self {
            dir,
            ws,
            ctx,
            process,
        }
    }
    fn files(&self) -> FileService {
        FileService::new(self.ws.clone())
    }
    fn git(&self) -> GitService {
        GitService::new(self.process.clone(), git_program()).unwrap()
    }
    fn shell(&self, command: &str) -> ProcessRequest {
        ProcessRequest::argv(
            posix_shell(),
            vec!["-c".into(), command.into()],
            self.ctx.workspace.cwd.clone(),
        )
    }
    fn lsp_config(&self) -> LspConfig {
        LspConfig {
            executable: if cfg!(windows) {
                program_on_path("python").unwrap_or_else(|| PathBuf::from("python.exe"))
            } else {
                PathBuf::from("/usr/bin/python3")
            },
            args: vec![format!(
                "{}/tests/fixtures/b_lsp.py",
                env!("CARGO_MANIFEST_DIR")
            )],
            env: BTreeMap::new(),
            root: self.ctx.workspace.root.clone(),
            language: "rust".into(),
            settings: json!({}),
            initialization_options: json!({}),
        }
    }
    fn rg(&self) -> SearchService {
        let source = std::env::var("JIUWEN_TEST_RG").unwrap_or_else(|_| {
            program_on_path("rg")
                .expect("provide JIUWEN_TEST_RG")
                .to_string_lossy()
                .into()
        });
        let path = self.dir.join(if cfg!(windows) {
            "rg-sidecar.exe"
        } else {
            "rg-sidecar"
        });
        fs::copy(source, &path).expect("provide JIUWEN_TEST_RG absolute executable");
        let version = std::process::Command::new(&path)
            .arg("--version")
            .output()
            .unwrap();
        let version = String::from_utf8(version.stdout)
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .to_owned();
        SearchService::new(
            self.process.clone(),
            RgManifest {
                sha256: revision(&fs::read(&path).unwrap()),
                executable: path,
                version,
                platform: format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH),
                license: "MIT OR Unlicense".into(),
            },
        )
        .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
fn program_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let candidates = if cfg!(windows) {
        vec![format!("{name}.exe"), name.to_string()]
    } else {
        vec![name.to_string()]
    };
    std::env::split_paths(&path).find_map(|dir| {
        candidates.iter().find_map(|file| {
            let candidate = dir.join(file);
            candidate.is_file().then(|| candidate)
        })
    })
}

fn git_program() -> PathBuf {
    if cfg!(windows) {
        program_on_path("git").unwrap_or_else(|| PathBuf::from("git.exe"))
    } else {
        PathBuf::from("/usr/bin/git")
    }
}

/// POSIX shell. On Windows this is Git's `sh.exe`, not `cmd` and not the WSL stub.
fn posix_shell() -> PathBuf {
    if cfg!(not(windows)) {
        return PathBuf::from("/bin/sh");
    }
    if let Some(git) = program_on_path("git") {
        if let Some(dir) = git.parent() {
            for relative in ["../usr/bin/sh.exe", "../bin/sh.exe", "sh.exe"] {
                let candidate = dir.join(relative);
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    program_on_path("sh").unwrap_or_else(|| PathBuf::from("sh.exe"))
}

fn git_cmd(root: &Path, args: &[&str]) -> String {
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let output = std::process::Command::new(git_program())
        .current_dir(root)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null)
        .env("GIT_CONFIG_SYSTEM", null)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}
#[test]
fn workspace_boundaries_restore_and_isolation() {
    let f = Fixture::new(false);
    let other = Fixture::new(false);
    fs::write(f.ctx.workspace.root.join("a"), "one").unwrap();
    fs::write(other.ctx.workspace.root.join("a"), "two").unwrap();
    assert!(f.ws.resolve(&f.ctx, Path::new("../data"), false).is_err());
    assert!(f
        .ws
        .resolve(&f.ctx, &other.ctx.workspace.root, false)
        .is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            &other.ctx.workspace.root,
            f.ctx.workspace.root.join("escape"),
        )
        .unwrap();
        assert!(f.ws.resolve(&f.ctx, Path::new("escape/a"), false).is_err());
        assert!(f.ws.resolve(&f.ctx, Path::new("escape/new"), true).is_err());
        std::os::unix::fs::symlink("a", f.ctx.workspace.root.join("inside")).unwrap();
        assert_eq!(
            f.files()
                .read(&f.ctx, Path::new("inside"), 1, 1, 100)
                .unwrap()
                .content,
            "1: one\n"
        );
    }
    let git_project = Fixture::new(true);
    let nested = git_project.ctx.workspace.root.join("nested");
    fs::create_dir(&nested).unwrap();
    let opened = git_project
        .ws
        .open(
            "project".into(),
            &nested,
            &git_project.dir.join("data"),
            &git_project.dir.join("temp"),
            ExecutionBackend::LocalControlled,
        )
        .unwrap();
    assert_eq!(opened.root, git_project.ctx.workspace.root);
    assert_eq!(opened.cwd, nested);
    let mut changed = f.ctx.workspace.clone();
    changed.cwd = other.ctx.workspace.root.clone();
    assert!(f.ws.bind(&f.ctx.identity, changed, vec![]).is_err());
    let mut sandbox = f.ctx.clone();
    sandbox.workspace.backend = ExecutionBackend::Sandbox { id: "s".into() };
    assert!(f.files().read(&sandbox, Path::new("a"), 1, 1, 100).is_err());
}
#[test]
fn file_write_creates_missing_parent_directories() {
    let f = Fixture::new(false);
    let files = f.files();
    // 叶子与父目录都不存在：「写到新目录里的新文件」是正常动作，不该让模型
    // 先绕一条 shell `mkdir`。
    files
        .write(&f.ctx, Path::new("deep/nested/dir/note.txt"), "hello", None)
        .unwrap();
    assert_eq!(
        fs::read_to_string(f.ctx.workspace.root.join("deep/nested/dir/note.txt")).unwrap(),
        "hello"
    );
    // 补父目录不能成为越界的口子：根外的绝对路径既不写成功，也不留下目录。
    let outside = f.dir.join("escape/deep/note.txt");
    assert!(files.write(&f.ctx, &outside, "x", None).is_err());
    assert!(!f.dir.join("escape").exists());
    assert!(files
        .write(&f.ctx, Path::new("sub/../note.txt"), "x", None)
        .is_err());
    #[cfg(unix)]
    {
        // 悬空链接不能充当祖先：顺着它补目录会落到链接目标上。
        std::os::unix::fs::symlink(
            f.dir.join("nowhere"),
            f.ctx.workspace.root.join("dangle"),
        )
        .unwrap();
        assert!(files
            .write(&f.ctx, Path::new("dangle/a.txt"), "x", None)
            .is_err());
        assert!(!f.dir.join("nowhere").exists());
    }
}
#[test]
fn file_read_batches_paths_and_isolates_failures() {
    let f = Fixture::new(false);
    let files = f.files();
    for name in ["a.txt", "b.txt"] {
        files
            .write(&f.ctx, Path::new(name), "line one\nline two\n", None)
            .unwrap();
    }
    let batch = files
        .read_many(&f.ctx, &["a.txt", "missing.txt", "b.txt"], 1, 200, 16384)
        .unwrap();
    assert_eq!(batch.len(), 3);
    match &batch[0] {
        FileReadEntry::Read(read) => {
            assert!(read.content.contains("1: line one"));
            assert_eq!(read.total_lines, 2);
        }
        other => panic!("expected a read, got {other:?}"),
    }
    // 一项缺失不拖垮整批：模型不必把同一批重跑一遍。
    assert!(matches!(
        &batch[1],
        FileReadEntry::Failed { error, .. } if error.starts_with("NotFound")
    ));
    assert!(matches!(&batch[2], FileReadEntry::Read(_)));
    // 超过条数上限直接拒绝，而不是悄悄截掉后面的文件。
    let many = vec!["a.txt"; MAX_BATCH_FILES + 1];
    assert!(files.read_many(&f.ctx, &many, 1, 200, 16384).is_err());
    // 正文总量封顶：读满 64 KB 之后，剩下的条目拿到空预算而不是继续放大上下文。
    files
        .write(&f.ctx, Path::new("big.txt"), &"line\n".repeat(4000), None)
        .unwrap();
    let over = files
        .read_many(&f.ctx, &["big.txt"; MAX_BATCH_FILES], 1, 4000, 16384)
        .unwrap();
    let total: usize = over
        .iter()
        .filter_map(|entry| match entry {
            FileReadEntry::Read(read) => Some(read.content.len()),
            FileReadEntry::Failed { .. } => None,
        })
        .sum();
    assert!(total <= MAX_BATCH_CHARS, "{total} exceeded the batch budget");
    assert!(over.iter().any(|entry| matches!(
        entry,
        FileReadEntry::Failed { error, .. } if error.contains("batch budget exhausted")
    )));
}
#[test]
fn file_versions_edit_binary_budget_and_artifact() {
    let f = Fixture::new(false);
    let files = f.files();
    files
        .write(&f.ctx, Path::new("blank-version"), "new", Some(""))
        .unwrap();
    for version in ["", " "] {
        assert!(matches!(
            files
                .write(
                    &f.ctx,
                    Path::new("blank-version"),
                    "overwrite",
                    Some(version)
                )
                .unwrap_err()
                .kind,
            ErrorKind::Conflict
        ));
    }
    assert_eq!(
        fs::read_to_string(f.ctx.workspace.root.join("blank-version")).unwrap(),
        "new"
    );
    let a = files
        .write(&f.ctx, Path::new("a"), "hello\nworld\n", None)
        .unwrap();
    assert!(files
        .write(&f.ctx, Path::new("a"), "overwrite", None)
        .is_err());
    let r = files.read(&f.ctx, Path::new("a"), 2, 1, 100).unwrap();
    assert_eq!(r.content, "2: world\n");
    assert_eq!(a.after, r.version);
    fs::write(f.ctx.workspace.root.join("a"), "user edit").unwrap();
    assert!(matches!(
        files
            .edit(&f.ctx, Path::new("a"), &a.after, "hello", "agent")
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    ));
    let r = files.read(&f.ctx, Path::new("a"), 1, 2, 100).unwrap();
    files
        .edit(&f.ctx, Path::new("a"), &r.version, "user", "agent")
        .unwrap();
    assert_eq!(
        fs::read_to_string(f.ctx.workspace.root.join("a")).unwrap(),
        "agent edit"
    );
    files
        .write(&f.ctx, Path::new("duplicate"), "xx xx", None)
        .unwrap();
    assert!(files
        .edit(
            &f.ctx,
            Path::new("duplicate"),
            &revision(b"xx xx"),
            "xx",
            "y"
        )
        .is_err());
    fs::write(f.ctx.workspace.root.join("binary"), [0, 255]).unwrap();
    assert_eq!(
        files
            .read(&f.ctx, Path::new("binary"), 1, 1, 100)
            .unwrap()
            .encoding,
        "binary-or-non-utf8"
    );
    let reference = artifact::save(&f.ctx, b"abcdef", true).unwrap();
    assert_eq!(artifact::read(&f.ctx, &reference, 2, 2).unwrap(), b"cd");
    let mut wrong = f.ctx.clone();
    wrong.identity.run_id = "other".into();
    assert!(artifact::read(&wrong, &reference, 0, 2).is_err());
}
#[tokio::test]
async fn shell_stream_cancel_grandchildren_and_exit_states() {
    let f = Fixture::new(false);
    let (tx, mut rx) = tokio::sync::mpsc::channel(32);
    let p = f.process.clone();
    let ctx = f.ctx.clone();
    let request = f.shell("echo first; (while :; do echo x >> marker; sleep 0.03; done) & wait");
    let task = tokio::spawn(async move { p.run(&ctx, request, Some(tx)).await });
    let first = tokio::time::timeout(Duration::from_secs(3), rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(String::from_utf8_lossy(&first.bytes).contains("first"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    f.ctx.cancel.cancel();
    let result = task.await.unwrap().unwrap();
    assert!(matches!(result.status, ProcessStatus::Cancelled));
    let marker = f.ctx.workspace.root.join("marker");
    let before = fs::read(&marker).unwrap();
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(before, fs::read(marker).unwrap());
    let f = Fixture::new(false);
    assert!(matches!(
        f.process
            .run(&f.ctx, f.shell("exit 7"), None)
            .await
            .unwrap()
            .status,
        ProcessStatus::Exited(7)
    ));
    let mut r = f.shell("sleep 10");
    r.timeout = Duration::from_millis(100);
    assert!(matches!(
        f.process.run(&f.ctx, r, None).await.unwrap().status,
        ProcessStatus::TimedOut
    ));
    let mut r = f.shell("");
    r.program = "/missing/b-program".into();
    assert!(matches!(
        f.process.run(&f.ctx, r, None).await.unwrap().status,
        ProcessStatus::SpawnFailed
    ));
}
#[tokio::test]
async fn dropped_invocation_is_joined_and_output_is_bounded() {
    let f = Fixture::new(false);
    let p = f.process.clone();
    let ctx = f.ctx.clone();
    let request = f.shell("while :; do echo live >> marker; sleep .02; done");
    let task = tokio::spawn(async move { p.run(&ctx, request, None).await });
    tokio::time::sleep(Duration::from_millis(150)).await;
    task.abort();
    let _ = task.await;
    f.process.quiesce(&f.ctx.identity).await.unwrap();
    let marker = f.ctx.workspace.root.join("marker");
    let before = fs::read(&marker).unwrap();
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(before, fs::read(marker).unwrap());
    let f = Fixture::new(false);
    let mut r = f.shell("yes x | head -c 200000");
    r.max_output = 100;
    r.max_artifact = 1000;
    let result = f.process.run(&f.ctx, r, None).await.unwrap();
    assert!(result.truncated);
    assert!(result.stdout.len() + result.stderr.len() <= 100);
    assert!(result.artifact.unwrap().bytes <= 1000);
}
#[tokio::test]
async fn rg_managed_binary_limits_ignore_special_paths_and_snapshot() {
    let f = Fixture::new(true);
    let search = f.rg();
    search.verify(&f.ctx).await.unwrap();
    fs::write(f.ctx.workspace.root.join(".gitignore"), "ignored\n").unwrap();
    fs::write(f.ctx.workspace.root.join("ignored"), "needle").unwrap();
    fs::write(f.ctx.workspace.root.join(".hidden"), "needle").unwrap();
    fs::write(f.ctx.workspace.root.join("a\n 空格.txt"), "needle needle\n").unwrap();
    let request = SearchRequest {
        query: Some("needle".into()),
        ..Default::default()
    };
    let r = search.search(&f.ctx, request.clone()).await.unwrap();
    assert!(!r.truncated, "{:?}", r.reason);
    assert_eq!(r.matches, 2);
    assert_eq!(r.matched_lines, 1);
    let page = artifact::read(&f.ctx, &r.artifact, 0, 10000).unwrap();
    fs::write(f.ctx.workspace.root.join("a\n 空格.txt"), "changed").unwrap();
    assert_eq!(page, artifact::read(&f.ctx, &r.artifact, 0, 10000).unwrap());
    let r = search.search(&f.ctx, request.clone()).await.unwrap();
    assert_eq!(r.matches, 0);
    assert!(!r.truncated);
    fs::write(f.ctx.workspace.root.join("many"), "needle\n".repeat(10000)).unwrap();
    let r = search
        .search(
            &f.ctx,
            SearchRequest {
                max_results: 3,
                ..request.clone()
            },
        )
        .await
        .unwrap();
    assert!(r.truncated);
    assert_eq!(r.records.len(), 3);
    fs::write(f.ctx.workspace.root.join("long"), "needle".repeat(100000)).unwrap();
    let r = search
        .search(
            &f.ctx,
            SearchRequest {
                path: "long".into(),
                ..request
            },
        )
        .await
        .unwrap();
    assert_eq!(r.reason.as_deref(), Some("record_size_budget"));
    let r = search
        .search(
            &f.ctx,
            SearchRequest {
                mode: SearchMode::Files,
                include: vec!["*.txt".into()],
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(r.records.len(), 1);
}
#[tokio::test]
async fn git_baseline_rename_staged_untracked_and_worktree_protection() {
    let f = Fixture::new(true);
    let git = f.git();
    let initial = git.status(&f.ctx).await.unwrap();
    assert!(initial.entries.is_empty());
    let head = initial.head.unwrap();
    fs::write(f.ctx.workspace.root.join("a.rs"), "fn changed() {}\n").unwrap();
    git_cmd(&f.ctx.workspace.root, &["add", "a.rs"]);
    fs::write(f.ctx.workspace.root.join("a.rs"), "fn user() {}\n").unwrap();
    fs::write(f.ctx.workspace.root.join("untracked"), "keep").unwrap();
    let baseline = git.baseline(&f.ctx).await.unwrap();
    assert!(baseline
        .status
        .entries
        .iter()
        .any(|e| e.index == 'M' && e.worktree == 'M'));
    assert!(baseline.status.entries.iter().any(|e| e.index == '?'));
    assert!(baseline.attribution.contains("uncertain"));
    assert!(!git.log(&f.ctx, 5).await.unwrap().is_empty());
    assert!(git
        .show(&f.ctx, &head)
        .await
        .unwrap()
        .content
        .contains("initial"));
    let worktrees = WorktreeService::open(git.clone(), &f.dir.join("data/leases.db")).unwrap();
    let target = f.dir.join("trees/wt space");
    let lease = worktrees.create(&f.ctx, &target, &head).await.unwrap();
    assert_eq!(lease.state, "ready");
    let binding =
        f.ws.open(
            "project".into(),
            &target,
            &f.dir.join("data"),
            &f.dir.join("temp"),
            ExecutionBackend::LocalControlled,
        )
        .unwrap();
    assert_eq!(binding.repo_id, f.ctx.workspace.repo_id);
    assert_ne!(binding.worktree_id, f.ctx.workspace.worktree_id);
    let mut child = f.ctx.identity.clone();
    child.run_id = "child".into();
    worktrees
        .retain(&f.ctx, &lease.id, &child, &binding)
        .unwrap();
    assert!(worktrees.remove(&f.ctx, &lease.id).await.is_err());
    worktrees.release(&f.ctx, &lease.id, &child).await.unwrap();
    fs::write(target.join("dirty"), "preserve").unwrap();
    assert!(worktrees.remove(&f.ctx, &lease.id).await.is_err());
    assert!(target.exists());
    fs::remove_file(target.join("dirty")).unwrap();
    let reopened = WorktreeService::open(git, &f.dir.join("data/leases.db")).unwrap();
    assert_eq!(reopened.recover(&f.ctx, &lease.id).unwrap().state, "ready");
    reopened.remove(&f.ctx, &lease.id).await.unwrap();
    assert!(!target.exists());
    assert_eq!(
        fs::read_to_string(f.ctx.workspace.root.join("untracked")).unwrap(),
        "keep"
    );
}
#[test]
fn rules_scope_refresh_required_budget_and_skill_content_revision() {
    let f = Fixture::new(false);
    let root = &f.ctx.workspace.root;
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::write(root.join("AGENTS.md"), "root").unwrap();
    fs::write(root.join("sub/AGENTS.md"), "child").unwrap();
    let spec = RuleSpec {
        filename: "AGENTS.md".into(),
        priority: 1,
        required: true,
    };
    let rules = ProjectRulesProvider::new(f.files(), vec![spec.clone()], 100).unwrap();
    let snap = rules.load(&f.ctx, &root.join("sub")).unwrap();
    assert_eq!(snap.entries.len(), 2);
    assert_eq!(snap.entries[1].scope, PathBuf::from("sub"));
    fs::write(root.join("sub/AGENTS.md"), "edited").unwrap();
    assert_ne!(
        rules.load(&f.ctx, &root.join("sub")).unwrap().revision,
        snap.revision
    );
    fs::remove_file(root.join("sub/AGENTS.md")).unwrap();
    assert_eq!(
        rules.load(&f.ctx, &root.join("sub")).unwrap().entries.len(),
        1
    );
    assert!(ProjectRulesProvider::new(f.files(), vec![spec], 1)
        .unwrap()
        .load(&f.ctx, root)
        .is_err());
    rules.bind(f.ctx.clone()).unwrap();
    assert!(ContextStateProvider::snapshot(&rules, &f.ctx.identity)
        .unwrap()
        .contains_key("project_rules"));
    fs::create_dir_all(root.join("skills/test")).unwrap();
    fs::write(
        root.join("skills/test/SKILL.md"),
        "---\ndescription: example\n---\nbody",
    )
    .unwrap();
    let skills = SkillsService::new(f.files(), vec![root.join("skills")]);
    let catalog = skills.discover(&f.ctx).unwrap();
    assert_eq!(catalog.len(), 1);
    assert!(skills
        .read(&f.ctx, "test", &catalog[0].revision)
        .unwrap()
        .contains("body"));
    fs::write(
        root.join("skills/test/SKILL.md"),
        "---\ndescription: changed\n---\nbody",
    )
    .unwrap();
    assert!(skills.read(&f.ctx, "test", &catalog[0].revision).is_err());
    assert_eq!(skills.discover(&f.ctx).unwrap()[0].description, "changed");
}
#[tokio::test]
async fn lsp_initialize_query_versions_crash_timeout_and_isolation() {
    let f = Fixture::new(true);
    let service = LspService::new(f.ws.clone());
    let session = service.acquire(&f.ctx, f.lsp_config()).await.unwrap();
    let path = f.ctx.workspace.root.join("a.rs");
    let doc = session
        .sync(&f.ctx, &path, "rust", "fn x() {}")
        .await
        .unwrap();
    assert_eq!(doc.version, 1);
    let doc = session
        .sync(&f.ctx, &path, "rust", "fn y() {}")
        .await
        .unwrap();
    assert_eq!(doc.version, 2);
    let hover = session.query(&f.ctx, "hover", &path, 0, 3).await.unwrap();
    assert_eq!(hover["contents"], "fixture hover");
    let d = session.diagnostics(&f.ctx).unwrap();
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].version, Some(2));
    assert!(d[0].current);
    let other = Fixture::new(true);
    assert!(session
        .query(&other.ctx, "hover", &path, 0, 3)
        .await
        .is_err());
    let e = session
        .request(&f.ctx, "fixture/slow", json!({}), Duration::from_millis(30))
        .await
        .unwrap_err();
    assert!(matches!(e.kind, ErrorKind::Deadline));
    session.close().await.unwrap();
    let session = service.acquire(&f.ctx, f.lsp_config()).await.unwrap();
    assert!(session
        .request(&f.ctx, "fixture/crash", json!({}), Duration::from_secs(2))
        .await
        .is_err());
    session.close().await.unwrap();
    service.quiesce(&f.ctx.identity).await.unwrap();
}
#[tokio::test]
async fn mcp_core_transport_ownership_error_and_cancellation() {
    let mut f = Fixture::new(false);
    let tools = McpTool::connect(
        f.ws.clone(),
        &f.ctx,
        "fixture",
        "/usr/bin/python3".into(),
        vec![format!(
            "{}/tests/fixtures/b_mcp.py",
            env!("CARGO_MANIFEST_DIR")
        )],
        BTreeMap::new(),
    )
    .await
    .unwrap();
    let tool = tools[0].clone();
    f.ctx.allowed_tools.insert(tool.name().into());
    let result = tool.invoke(&f.ctx, json!({"text":"hello"})).await.unwrap();
    assert!(result["content"].as_str().unwrap().ends_with(":hello"));
    let other = Fixture::new(false);
    assert!(tool
        .invoke(&other.ctx, json!({"text":"hello"}))
        .await
        .is_err());
    assert!(tool.invoke(&f.ctx, json!({"text":"error"})).await.is_err());
    let tools = McpTool::connect(
        f.ws.clone(),
        &f.ctx,
        "fixture2",
        "/usr/bin/python3".into(),
        vec![format!(
            "{}/tests/fixtures/b_mcp.py",
            env!("CARGO_MANIFEST_DIR")
        )],
        BTreeMap::new(),
    )
    .await
    .unwrap();
    let tool = tools[0].clone();
    f.ctx.allowed_tools.insert(tool.name().into());
    let ctx = f.ctx.clone();
    let task = tokio::spawn(async move { tool.invoke(&ctx, json!({"text":"slow"})).await });
    tokio::time::sleep(Duration::from_millis(50)).await;
    f.ctx.cancel.cancel();
    assert!(matches!(
        task.await.unwrap().unwrap_err().kind,
        ErrorKind::Cancelled
    ));
    tools[0].cancel_and_wait(&f.ctx, "call").await.unwrap();
}
#[tokio::test]
async fn durable_gate_denial_and_file_tool_success() {
    use async_trait::async_trait;
    use openjiuwen_core::models::ToolCall;
    use openjiuwen_harness::runtime::{executor::DurableToolExecutor, store::InMemorySessionStore};
    struct Deny;
    #[async_trait]
    impl ToolGate for Deny {
        async fn decide(&self, _: &ToolExecutionContext, _: &ToolCall) -> Result<ToolDecision> {
            Ok(ToolDecision::Deny {
                reason: "fixture policy".into(),
            })
        }
    }
    let f = Fixture::new(false);
    let tools = CodingTool::all(f.files(), f.process.clone());
    let tool = tools
        .into_iter()
        .find(|t| t.name() == "file_write")
        .unwrap();
    assert!(tool
        .invoke(&f.ctx, json!({"path":"ok","content":"hello"}))
        .await
        .is_ok());
    assert!(tool
        .invoke(
            &f.ctx,
            json!({"path":"bad","content":"hello","append":true})
        )
        .await
        .is_err());
    assert!(!f.ctx.workspace.root.join("bad").exists());
    let executor = DurableToolExecutor::new(
        Arc::new(InMemorySessionStore::default()),
        Arc::new(Deny),
        vec![tool],
    )
    .unwrap();
    let state = executor
        .start(
            &f.ctx,
            vec![ToolCall::new(
                "deny",
                "file_write",
                &json!({"path":"denied","content":"must not write"}).to_string(),
            )],
        )
        .await
        .unwrap();
    assert!(matches!(
        state.completed[0].outcome,
        ToolOutcome::Denied { .. }
    ));
    assert!(!f.ctx.workspace.root.join("denied").exists());
}
#[tokio::test]
async fn git_reads_disable_user_filters_and_parse_rename() {
    let f = Fixture::new(true);
    git_cmd(&f.ctx.workspace.root, &["mv", "a.rs", "renamed space.rs"]);
    let status = f.git().status(&f.ctx).await.unwrap();
    let rename = status.entries.iter().find(|e| e.index == 'R').unwrap();
    assert_eq!(rename.original_path.as_deref(), Some(b"a.rs".as_slice()));
    fs::write(
        f.ctx.workspace.root.join(".gitattributes"),
        "*.rs filter=evil\n",
    )
    .unwrap();
    git_cmd(
        &f.ctx.workspace.root,
        &["config", "filter.evil.clean", "touch FILTER_EXECUTED; cat"],
    );
    git_cmd(
        &f.ctx.workspace.root,
        &["config", "filter.evil.required", "true"],
    );
    fs::write(f.ctx.workspace.root.join("renamed space.rs"), "fn x() {}\n").unwrap();
    f.git().status(&f.ctx).await.unwrap();
    f.git().diff(&f.ctx, false, None).await.unwrap();
    assert!(!f.ctx.workspace.root.join("FILTER_EXECUTED").exists());
}
#[tokio::test]
async fn two_workspaces_concurrent_shell_and_file_tools() {
    let a = Fixture::new(false);
    let b = Fixture::new(false);
    let (ra, rb) = tokio::join!(
        a.process.run(&a.ctx, a.shell("echo A > same; pwd"), None),
        b.process.run(&b.ctx, b.shell("echo B > same; pwd"), None)
    );
    assert_ne!(ra.unwrap().stdout, rb.unwrap().stdout);
    assert_eq!(
        a.files()
            .read(&a.ctx, Path::new("same"), 1, 1, 100)
            .unwrap()
            .content,
        "1: A\n"
    );
    assert_eq!(
        b.files()
            .read(&b.ctx, Path::new("same"), 1, 1, 100)
            .unwrap()
            .content,
        "1: B\n"
    );
}
#[tokio::test]
async fn worktree_missing_recovery_lock_and_unmerged_preservation() {
    let f = Fixture::new(true);
    let git = f.git();
    let head = git.status(&f.ctx).await.unwrap().head.unwrap();
    let service = WorktreeService::open(git, &f.dir.join("data/wt.db")).unwrap();
    let target = f.dir.join("trees/one");
    let lease = service.create(&f.ctx, &target, &head).await.unwrap();
    fs::write(target.join("new"), "new").unwrap();
    git_cmd(&target, &["add", "new"]);
    git_cmd(&target, &["commit", "-qm", "unmerged"]);
    assert!(service.remove(&f.ctx, &lease.id).await.is_err());
    fs::rename(&target, f.dir.join("trees/moved")).unwrap();
    assert_eq!(
        service.recover(&f.ctx, &lease.id).unwrap().state,
        "recovery_required"
    );
}
#[tokio::test]
#[ignore = "100,000-file performance fixture; run via check-coding-b-scale.sh"]
async fn scale_100k_three_searches() {
    let f = Fixture::new(false);
    let start = std::time::Instant::now();
    for dir in 0..100 {
        let path = f.ctx.workspace.root.join(format!("d{dir:03}"));
        fs::create_dir(&path).unwrap();
        for n in 0..1000 {
            fs::write(path.join(format!("f{n:04}.txt")), "needle\n").unwrap();
        }
    }
    let build = start.elapsed().as_millis();
    let search = f.rg();
    let request = SearchRequest {
        query: Some("needle".into()),
        max_results: 500,
        max_bytes: 512 * 1024,
        ..Default::default()
    };
    let (a, b, c) = tokio::join!(
        search.search(&f.ctx, request.clone()),
        search.search(&f.ctx, request.clone()),
        search.search(&f.ctx, request)
    );
    let responses = [a.unwrap(), b.unwrap(), c.unwrap()];
    for r in &responses {
        assert!(r.truncated);
        assert!(r.records.len() <= 200);
        assert!(r.artifact.bytes <= 512 * 1024);
    }
    #[cfg(unix)]
    unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        println!("scale files=100000 parallel=3 fixture_ms={build} self_maxrss_native_units={} first_ms={:?} total_ms={:?}",usage.ru_maxrss,responses.iter().map(|r|r.first_result_ms).collect::<Vec<_>>(),responses.iter().map(|r|r.elapsed_ms).collect::<Vec<_>>());
    }
    let ctx = f.ctx.clone();
    let task_search = search.clone();
    let task = tokio::spawn(async move {
        task_search
            .search(
                &ctx,
                SearchRequest {
                    mode: SearchMode::Files,
                    max_results: 100000,
                    max_bytes: 16 * 1024 * 1024,
                    ..Default::default()
                },
            )
            .await
    });
    tokio::time::sleep(Duration::from_millis(10)).await;
    let t = std::time::Instant::now();
    f.ctx.cancel.cancel();
    let response = task.await.unwrap();
    assert!(
        response
            .as_ref()
            .is_err_and(|e| matches!(e.kind, ErrorKind::Cancelled))
            || response.as_ref().is_ok_and(|r| r.truncated)
    );
    println!("scale cancellation_ms={}", t.elapsed().as_millis());
}
#[tokio::test]
#[ignore = "requires JIUWEN_PYRIGHT_JS and JIUWEN_NODE absolute paths"]
async fn live_python_lsp() {
    let f = Fixture::new(false);
    let service = LspService::new(f.ws.clone());
    let script = std::env::var("JIUWEN_PYRIGHT_JS").expect("JIUWEN_PYRIGHT_JS required");
    let node = std::env::var("JIUWEN_NODE").expect("JIUWEN_NODE required");
    let cfg = LspConfig {
        executable: node.into(),
        args: vec![script, "--stdio".into()],
        env: BTreeMap::from([("PATH".into(), "/usr/bin:/bin:/usr/local/bin".into())]),
        root: f.ctx.workspace.root.clone(),
        language: "python".into(),
        settings: json!({"python":{"pythonPath":"/usr/bin/python3","analysis":{"diagnosticMode":"openFilesOnly","typeCheckingMode":"basic"}}}),
        initialization_options: json!({}),
    };
    let session = service.acquire(&f.ctx, cfg).await.unwrap();
    let path = f.ctx.workspace.root.join("example.py");
    fs::write(
        &path,
        "def greet(name: str) -> str:\n    return name\n\ngreet('hello')\n",
    )
    .unwrap();
    session
        .sync(&f.ctx, &path, "python", &fs::read_to_string(&path).unwrap())
        .await
        .unwrap();
    let mut hover = serde_json::Value::Null;
    for _ in 0..30 {
        hover = session
            .query(&f.ctx, "hover", &path, 0, 5)
            .await
            .unwrap_or_else(|e| panic!("{e:?}, logs={:?}", session.logs()));
        if !hover.is_null() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!hover.is_null(), "real pyright hover required");
    let def = session
        .query(&f.ctx, "definition", &path, 3, 2)
        .await
        .unwrap();
    assert!(!def.is_null());
    let doc = session
        .sync(
            &f.ctx,
            &path,
            "python",
            "def greet(name: str) -> str:\n    return 42\n",
        )
        .await
        .unwrap();
    let mut seen = false;
    for _ in 0..50 {
        let d = session.diagnostics(&f.ctx).unwrap();
        if d.iter()
            .any(|d| d.version == Some(doc.version) && d.current && !d.items.is_empty())
        {
            seen = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(seen, "versioned diagnostic after real Python edit");
    println!("live Python hover={hover} document_version={}", doc.version);
    session.shutdown(&f.ctx).await.unwrap();
}
#[tokio::test]
#[ignore = "requires JIUWEN_RUST_ANALYZER absolute path"]
async fn live_rust_lsp() {
    let f = Fixture::new(false);
    let service = LspService::new(f.ws.clone());
    let server = std::env::var("JIUWEN_RUST_ANALYZER").expect("JIUWEN_RUST_ANALYZER required");
    let path = f.ctx.workspace.root.join("lib.rs");
    fs::write(&path, "pub fn answer() -> u32 { 42 }\n").unwrap();
    fs::write(f.ctx.workspace.root.join("Cargo.toml"),"[package]\nname = \"lsp_fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[lib]\npath = \"lib.rs\"\n".replace("\\\"","\"")).unwrap();
    let cfg = LspConfig {
        executable: server.into(),
        args: vec![],
        env: BTreeMap::from([("PATH".into(), "/usr/bin:/bin:/usr/local/bin".into())]),
        root: f.ctx.workspace.root.clone(),
        language: "rust".into(),
        settings: json!({"rust-analyzer":{"linkedProjects":[f.ctx.workspace.root.join("Cargo.toml")],"checkOnSave":false,"diagnostics":{"enable":true,"experimental":{"enable":true}}}}),
        initialization_options: json!({"linkedProjects":[f.ctx.workspace.root.join("Cargo.toml")],"checkOnSave":false,"diagnostics":{"enable":true,"experimental":{"enable":true}},"cargo":{"buildScripts":{"enable":false}},"procMacro":{"enable":false}}),
    };
    let session = service.acquire(&f.ctx, cfg).await.unwrap();
    session
        .sync(&f.ctx, &path, "rust", &fs::read_to_string(&path).unwrap())
        .await
        .unwrap();
    let mut hover = serde_json::Value::Null;
    for _ in 0..50 {
        hover = session
            .query(&f.ctx, "hover", &path, 0, 8)
            .await
            .unwrap_or(serde_json::Value::Null);
        if !hover.is_null() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!hover.is_null(), "real rust-analyzer hover required");
    let doc = session
        .sync(
            &f.ctx,
            &path,
            "rust",
            "mod definitely_missing;\npub fn answer() -> u32 { 42 }\n",
        )
        .await
        .unwrap();
    let mut seen = false;
    for _ in 0..50 {
        session.pull_diagnostics(&f.ctx, &path).await.unwrap();
        if session
            .diagnostics(&f.ctx)
            .unwrap()
            .iter()
            .any(|d| d.version == Some(doc.version) && d.current && !d.items.is_empty())
        {
            seen = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if !seen {
        let uri = url::Url::from_file_path(&path).unwrap().to_string();
        println!(
            "RA text={:?}",
            session
                .request(
                    &f.ctx,
                    "rust-analyzer/viewFileText",
                    json!({"uri":uri}),
                    Duration::from_secs(5)
                )
                .await
        );
        let status = session
            .request(
                &f.ctx,
                "rust-analyzer/analyzerStatus",
                json!({"textDocument":{"uri":uri}}),
                Duration::from_secs(5),
            )
            .await;
        println!(
            "RA file status={}",
            status
                .unwrap_or_default()
                .as_str()
                .unwrap_or("")
                .chars()
                .take(2500)
                .collect::<String>()
        );
    }
    assert!(
        seen,
        "versioned Rust diagnostic required; diagnostics={:?}; logs={:?}",
        session.diagnostics(&f.ctx),
        session.logs()
    );
    println!("live Rust hover={hover} document_version={}", doc.version);
    session.shutdown(&f.ctx).await.unwrap();
}
#[tokio::test]
async fn file_tool_synchronizes_lsp_and_child_resources_release() {
    use openjiuwen_harness::{
        services::workspace::resources::WorkspaceResources,
        subagents::{ChildResources, ChildSnapshot},
    };
    let f = Fixture::new(true);
    let lsp = LspService::new(f.ws.clone());
    let session = lsp.acquire(&f.ctx, f.lsp_config()).await.unwrap();
    let tools = CodingTool::all_with_lsp(f.files(), f.process.clone(), lsp.clone());
    let write = tools
        .into_iter()
        .find(|t| t.name() == "file_write")
        .unwrap();
    let result = write
        .invoke(&f.ctx, json!({"path":"new.rs","content":"fn value() {}"}))
        .await
        .unwrap();
    assert_eq!(result["lsp"]["synced"], true);
    assert_eq!(result["lsp"]["documents"][0]["version"], 1);
    let git = f.git();
    let head = git.status(&f.ctx).await.unwrap().head.unwrap();
    let wt = WorktreeService::open(git, &f.dir.join("data/child.db")).unwrap();
    let lease = wt
        .create_branch(
            &f.ctx,
            &f.dir.join("trees/child"),
            &head,
            Some("fixture-child"),
        )
        .await
        .unwrap();
    let mut identity = f.ctx.identity.clone();
    identity.session_id = "child-session".into();
    identity.run_id = "child-run".into();
    identity.parent_run_id = Some(f.ctx.identity.run_id.clone());
    let binding =
        f.ws.open(
            "project".into(),
            &lease.path,
            &f.dir.join("data"),
            &f.dir.join("temp"),
            ExecutionBackend::LocalControlled,
        )
        .unwrap();
    let child = ChildSnapshot {
        identity: identity.clone(),
        parent: f.ctx.identity.clone(),
        workspace: binding,
        lease_id: Some(lease.id.clone()),
        allowed_tools: f.ctx.allowed_tools.clone(),
        depth: 1,
        state: RunState::Queued,
        result: None,
        result_consumed: false,
        pending: None,
    };
    let resources = WorkspaceResources::new(f.ws.clone(), f.process.clone(), lsp, wt.clone());
    resources.register_parent(f.ctx.clone()).unwrap();
    resources.retain(&child).await.unwrap();
    resources.retain(&child).await.unwrap();
    assert_eq!(wt.get(&lease.id).unwrap().references.len(), 1);
    let mut child_ctx = f.ctx.clone();
    child_ctx.identity = child.identity.clone();
    child_ctx.workspace = child.workspace.clone();
    let request = ProcessRequest::argv(
        "/bin/sh",
        vec!["-c".into(), "echo child > a.rs".into()],
        child_ctx.workspace.cwd.clone(),
    );
    resources
        .process
        .run(&child_ctx, request, None)
        .await
        .unwrap();
    assert_eq!(
        fs::read_to_string(f.ctx.workspace.root.join("a.rs")).unwrap(),
        "fn main() {}\n"
    );
    let search = f.rg();
    assert_eq!(
        search
            .search(
                &child_ctx,
                SearchRequest {
                    path: "a.rs".into(),
                    query: Some("child".into()),
                    ..Default::default()
                }
            )
            .await
            .unwrap()
            .matches,
        1
    );
    assert_eq!(
        search
            .search(
                &f.ctx,
                SearchRequest {
                    path: "a.rs".into(),
                    query: Some("child".into()),
                    ..Default::default()
                }
            )
            .await
            .unwrap()
            .matches,
        0
    );
    let mut config = f.lsp_config();
    config.root = child_ctx.workspace.root.clone();
    let child_lsp = resources.lsp.acquire(&child_ctx, config).await.unwrap();
    let child_path = child_ctx.workspace.root.join("a.rs");
    child_lsp
        .sync(&child_ctx, &child_path, "rust", "child")
        .await
        .unwrap();
    let definition = child_lsp
        .query(&child_ctx, "definition", &child_path, 0, 0)
        .await
        .unwrap();
    assert_eq!(
        definition["uri"],
        url::Url::from_file_path(&child_path).unwrap().to_string()
    );

    assert!(resources.quiesce(&child).await.is_err());
    resources
        .confirm_worker_stopped(&child.identity, "fixture: no runtime worker was started")
        .unwrap();
    resources.quiesce(&child).await.unwrap();
    resources.release(&child).await.unwrap();
    assert!(wt.get(&lease.id).unwrap().references.is_empty());
    assert!(lease.path.exists());
    session.close().await.unwrap();
}
#[tokio::test]
async fn durable_suspend_restart_original_file_call_once() {
    use async_trait::async_trait;
    use openjiuwen_core::models::ToolCall;
    use openjiuwen_harness::runtime::{executor::DurableToolExecutor, store_sqlite::SqliteSessionStore};
    struct Suspend;
    #[async_trait]
    impl ToolGate for Suspend {
        async fn decide(&self, _: &ToolExecutionContext, _: &ToolCall) -> Result<ToolDecision> {
            Ok(ToolDecision::Suspend {
                prompt: "approve fixture write".into(),
            })
        }
    }
    let f = Fixture::new(false);
    let path = f.dir.join("data/runtime.db");
    let tool = CodingTool::all(f.files(), f.process.clone())
        .into_iter()
        .find(|t| t.name() == "file_write")
        .unwrap();
    let store = Arc::new(SqliteSessionStore::open(&path).unwrap());
    let executor = DurableToolExecutor::new(store, Arc::new(Suspend), vec![tool.clone()]).unwrap();
    let snapshot = executor
        .start(
            &f.ctx,
            vec![ToolCall::new(
                "write",
                "file_write",
                &json!({"path":"approved","content":"one"}).to_string(),
            )],
        )
        .await
        .unwrap();
    assert_eq!(snapshot.state, RunState::WaitingInput);
    assert!(!f.ctx.workspace.root.join("approved").exists());
    let id = snapshot.pending.unwrap().id;
    drop(executor);
    let executor = DurableToolExecutor::new(
        Arc::new(SqliteSessionStore::open(&path).unwrap()),
        Arc::new(Suspend),
        vec![tool],
    )
    .unwrap();
    let completed = executor
        .resume(&f.ctx, &id, "approval", true)
        .await
        .unwrap();
    assert_eq!(completed.state, RunState::Completed);
    assert!(matches!(
        completed.completed[0].outcome,
        ToolOutcome::Success(_)
    ));
    executor
        .resume(&f.ctx, &id, "approval", true)
        .await
        .unwrap();
    assert_eq!(
        fs::read_to_string(f.ctx.workspace.root.join("approved")).unwrap(),
        "one"
    );
}
#[test]
fn persisted_binding_detects_replaced_non_git_directory() {
    let f = Fixture::new(false);
    fs::rename(&f.ctx.workspace.root, f.dir.join("old-project")).unwrap();
    fs::create_dir(&f.ctx.workspace.root).unwrap();
    assert!(f.ws.snapshot(&f.ctx).is_err());
    let restarted = WorkspaceService::default();
    assert!(restarted
        .bind(
            &f.ctx.identity,
            f.ctx.workspace.clone(),
            vec![f.dir.join("trees")]
        )
        .is_err());
}
#[tokio::test]
async fn published_file_receipt_failure_requires_reconciliation() {
    use async_trait::async_trait;
    use openjiuwen_core::models::ToolCall;
    use openjiuwen_harness::runtime::{executor::DurableToolExecutor, store::InMemorySessionStore};
    struct Allow;
    #[async_trait]
    impl ToolGate for Allow {
        async fn decide(&self, _: &ToolExecutionContext, _: &ToolCall) -> Result<ToolDecision> {
            Ok(ToolDecision::Allow)
        }
    }
    let f = Fixture::new(false);
    let owner = revision(serde_json::to_string(&f.ctx.identity).unwrap().as_bytes());
    fs::write(
        f.ctx.workspace.temp_dir.join(owner),
        "block receipt directory",
    )
    .unwrap();
    let tool = CodingTool::all(f.files(), f.process.clone())
        .into_iter()
        .find(|t| t.name() == "file_write")
        .unwrap();
    let executor = DurableToolExecutor::new(
        Arc::new(InMemorySessionStore::default()),
        Arc::new(Allow),
        vec![tool],
    )
    .unwrap();
    let state = executor
        .start(
            &f.ctx,
            vec![ToolCall::new(
                "uncertain",
                "file_write",
                &json!({"path":"published","content":"written"}).to_string(),
            )],
        )
        .await
        .unwrap();
    assert_eq!(state.state, RunState::RecoveryRequired);
    assert_eq!(state.in_flight.as_deref(), Some("uncertain"));
    assert!(state.completed.is_empty());
    assert_eq!(
        fs::read_to_string(f.ctx.workspace.root.join("published")).unwrap(),
        "written"
    );
}

#[test]
fn skill_packages_resources_versions_and_scope() {
    let f = Fixture::new(false);
    let root = f.ctx.workspace.root.join("skills");
    fs::create_dir(&root).unwrap();
    let content =
        b"---\nname: bundled\ndescription: resource fixture\n---\nRead references/guide.md.";
    let files = BTreeMap::from([
        ("SKILL.md".into(), content.to_vec()),
        (
            "references/guide.md".into(),
            "中文 guide".as_bytes().to_vec(),
        ),
        ("scripts/check.sh".into(), b"echo verified\n".to_vec()),
        ("assets/blob.bin".into(), vec![0xff, 0x00]),
    ]);
    openjiuwen_harness::services::skills::bundle::install(&root, "bundled", &files).unwrap();
    assert!(
        openjiuwen_harness::services::skills::bundle::install(&root, "bundled", &files).is_err()
    );
    let service = SkillsService::new(f.files(), vec![root.clone()]);
    let entry = &service.discover(&f.ctx).unwrap()[0];
    let resources = service
        .resources(&f.ctx, "bundled", &entry.revision)
        .unwrap();
    assert_eq!(resources.len(), 4);
    let guide = resources
        .iter()
        .find(|r| r.path == "references/guide.md")
        .unwrap();
    assert_eq!(
        service
            .read_resource(
                &f.ctx,
                "bundled",
                &entry.revision,
                &guide.path,
                &guide.revision
            )
            .unwrap(),
        "中文 guide"
    );
    fs::write(root.join("bundled/references/guide.md"), "external change").unwrap();
    assert_eq!(
        service
            .read_resource(
                &f.ctx,
                "bundled",
                &entry.revision,
                &guide.path,
                &guide.revision
            )
            .unwrap_err()
            .kind,
        ErrorKind::Conflict
    );
    assert!(service
        .read_resource(&f.ctx, "bundled", &entry.revision, "../SKILL.md", "x")
        .is_err());
    let invalid = BTreeMap::from([
        ("SKILL.md".into(), content.to_vec()),
        ("../escape".into(), vec![1]),
    ]);
    assert!(
        openjiuwen_harness::services::skills::bundle::install(&root, "invalid", &invalid).is_err()
    );
    assert!(!root.join("invalid").exists());
    assert!(!f.ctx.workspace.root.join("escape").exists());
    // A file/directory collision fails before publishing any part of a package.
    let collision = BTreeMap::from([
        ("SKILL.md".into(), content.to_vec()),
        ("a".into(), vec![1]),
        ("a/b".into(), vec![2]),
    ]);
    assert!(
        openjiuwen_harness::services::skills::bundle::install(&root, "collision", &collision)
            .is_err()
    );
    assert!(!root.join("collision").exists());
    assert!(fs::read_dir(&root).unwrap().all(|e| !e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".bundle-")));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            f.ctx.workspace.root.join("outside"),
            root.join("bundled/link"),
        )
        .unwrap();
        assert!(service
            .resources(&f.ctx, "bundled", &entry.revision)
            .is_err());
        assert!(service
            .read_resource(&f.ctx, "bundled", &entry.revision, "link", "x")
            .is_err());
    }
}
