//! 架构门禁：`agent_base` 的层位 + `duplexagent` 对 agent 实现模块的零接触
//! （方案 `jiuwen-core-agent基础能力抽取-方案与计划.md` §6.2 / C07）。
//! 架构约束见 `docs/architecture/ARCHITECTURE.zh.md`。
//!
//! 为什么是源码扫描而不是编译期检查：`use crate::react_agent::…` 这类上行边在本
//! crate 内**照样能编过**（模块环是允许的），它只违反分层约定——所以要用 grep 式
//! 的门禁把它拦在提交前。写法镜像 `tests/arch_multi_agent_layers.rs`、
//! `tests/arch_skills_layers.rs`。
//!
//! 2026-11-01（C04/C05/C06）：所有 agent 共用的契约与底座（`BaseAgent`、
//! `AgentCard`、能力/回调管理、提示词、中断、`ReActConfig`、rail 契约与写回通道）
//! 独立为 `src/agent_base/`，与 `react_agent` / `controller_agent` / `duplexagent`
//! 并列、**无反向依赖**；注册表三拆后 `duplexagent` 也不再命名另两个实现模块。
//!
//! 断言（三条）：
//! 1. `src/agent_base/**` 不得命名 `crate::react_agent` / `crate::controller_agent` /
//!    `crate::multi_agent` / `crate::workflow` / `crate::runner` / `crate::a2a` /
//!    `crate::duplexagent` / `crate::remote_agent_access` / `crate::agents`；例外：
//!    - `ability.rs` 的远端派发分支可命名 `crate::remote_agent_access`（该分支
//!      整体挂 `a2a_remote` feature，架构文档"端口与远程访问"节；粗口径扫描
//!      不剥 feature cfg，文件级除名，见断言 6 同款口径）；其余**按行**例外：
//!    - `crate::controller` 只许 `crate::controller::task::TaskStatus` 这一型
//!      （`AgentResult::status` 的类型，第 3 层下行取值，不构成编排依赖）。
//! 2. 双工、协议适配及其共享组件不直接引用其他 Agent 实现、Runner 或 A2A 栈。
//!    文本和语音通过同一 SessionEngine 提交轮次。
//! 3. 扫描面自检（按锚点文件名断言）：目录被搬走或改名时本文件不得静默通过。

use std::fs;
use std::path::{Path, PathBuf};

/// `agent_base` 不得命名的同仓模块（第 4 层实现模块与更高层）。
const FORBIDDEN_IN_AGENT_BASE: &[&str] = &[
    "crate::react_agent",
    "crate::controller_agent",
    "crate::duplexagent",
    "crate::multi_agent",
    "crate::workflow",
    "crate::runner",
    "crate::a2a",
    "crate::remote_agent_access",
    "crate::agents",
];

/// 会话适配器不得绕过宿主端口访问其他 Agent 实现或远程传输栈。
const FORBIDDEN_IN_DUPLEX: &[&str] = &[
    "crate::react_agent",
    "crate::controller_agent",
    "crate::multi_agent",
    "crate::runner",
    "crate::remote_agent_access",
    "crate::a2a",
];

/// 唯一允许 `crate::remote_agent_access` 的文件（断言 1 的文件级例外）：
/// `a2a_remote` feature 下的远端派发分支（`resolve_remote_agent_by_card`）。
const REMOTE_ACCESS_EXCEPTION_FILE: &str = "src/agent_base/ability.rs";
/// `crate::controller` 的唯一允许形态。
const CONTROLLER_ALLOWED: &str = "crate::controller::task::TaskStatus";

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// 递归收集 `dir` 下的 `.rs` 文件。
fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// 去掉注释后的代码行（`//`/`//!`/`///` 开头整行跳过；行尾注释剥掉），并在
/// 首个 `#[cfg(test)]` 处整体截断——门禁考察的是**生产代码**的分层。
fn code_lines(src: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (lineno, raw) in src.lines().enumerate() {
        if raw.trim_start().starts_with("#[cfg(test)]") {
            break;
        }
        let trimmed = raw.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        let code = match trimmed.split_once("//") {
            Some((before, _)) => before,
            None => trimmed,
        };
        out.push((lineno + 1, code.to_string()));
    }
    out
}

/// 相对仓库/清单根的可读路径（统一用 `/`）。
fn rel_path(file: &Path) -> String {
    file.strip_prefix(manifest())
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

/// 断言 1：`agent_base` 不得命名第 4 层实现模块与更高层。
#[test]
fn agent_base_must_not_name_agent_impl_modules_or_upper_layers() {
    let mut files = Vec::new();
    rust_files(&manifest().join("src/agent_base"), &mut files);

    // 扫描面自检：目录若被搬走或改名，本断言不得静默通过——按**名字**锚定。
    let rels: Vec<String> = files.iter().map(|f| rel_path(f)).collect();
    for anchor in [
        "src/agent_base/base_agent.rs",
        "src/agent_base/agent_card.rs",
        "src/agent_base/rail/agent_ref.rs",
        "src/agent_base/rail/tool_call_inputs_with_meta.rs",
        "src/agent_base/rail/tool_call_inputs_with_meta_builder.rs",
    ] {
        assert!(
            rels.iter().any(|r| r == anchor),
            "扫描面异常：{anchor} 未落在扫描集内（实得 {} 个 .rs），门禁失去意义",
            rels.len()
        );
    }

    let mut violations = Vec::new();
    for file in &files {
        let rel = rel_path(file);
        let src =
            fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            for forbidden in FORBIDDEN_IN_AGENT_BASE {
                if line.contains(forbidden)
                    && !(rel == REMOTE_ACCESS_EXCEPTION_FILE
                        && *forbidden == "crate::remote_agent_access")
                {
                    violations.push(format!("{rel}:{lineno}: {line}"));
                }
            }
            // `crate::controller` 只许 `task::TaskStatus` 一型。
            if line.contains("crate::controller") && !line.contains(CONTROLLER_ALLOWED) {
                violations.push(format!(
                    "{rel}:{lineno}: {line}  <- crate::controller 例外只到 {CONTROLLER_ALLOWED}"
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "agent_base 命名了上层模块（架构门禁：第 4 层底座依赖边界，{} 处；\
         禁 {:?}）：\n{}",
        violations.len(),
        FORBIDDEN_IN_AGENT_BASE,
        violations.join("\n")
    );
}

/// 断言 2：双工执行、语音、协议适配及其共享组件均保持单向依赖。
#[test]
fn duplexagent_must_not_name_agent_impl_modules() {
    let mut files = vec![manifest().join("src/duplex_agent.rs")];
    // 共享实现按所属模块扫描，Rail 由上面的 agent_base 断言覆盖。
    for dir in [
        "src/duplex_agent",
        "src/common",
        "src/models",
        "src/context",
        "src/controller/schema",
    ] {
        rust_files(&manifest().join(dir), &mut files);
    }

    // 同时覆盖宿主入口、工具、语音、会话接口和会话循环。
    let rels: Vec<String> = files.iter().map(|f| rel_path(f)).collect();
    for anchor in [
        "src/duplex_agent/duplex/agent/mod.rs",
        "src/duplex_agent/duplex/agent/base.rs",
        "src/duplex_agent/duplex/agent/invocation.rs",
        "src/duplex_agent/duplex/agent/local_tools.rs",
        "src/duplex_agent/duplex/agent/ports.rs",
        "src/duplex_agent/duplex/agent/duplex_stream.rs",
        "src/duplex_agent/duplex/agent/session_output.rs",
        "src/duplex_agent/duplex/host/android.rs",
        "src/duplex_agent/duplex/host/output_queue.rs",
        "src/duplex_agent/duplex/agent/tools.rs",
        "src/duplex_agent/duplex/agent/inference.rs",
        "src/duplex_agent/duplex/host/voice_turn_runtime.rs",
        "src/duplex_agent/duplex/voice/voice_agent_turn_executor.rs",
        "src/duplex_agent/duplex/api/duplexagent/api/session/session_api.rs",
        "src/duplex_agent/duplex/core/duplexagent/sessionloop/async_react_loop.rs",
        "src/duplex_agent/protocol/common/duplexagent/sessionadapter/rpc_transport.rs",
        "src/duplex_agent/protocol/a2a/duplexagent/sessionadapter/remote_agent.rs",
        "src/duplex_agent/protocol/a2a/duplexagent/sessionadapter/a2a_remote_client.rs",
        "src/common/llm_task_scope.rs",
        "src/common/logging/ojw_log_support.rs",
        "src/models/http/model_http_engine.rs",
        "src/models/model_clients/framework_model_client.rs",
        "src/context/concurrent_context_engine.rs",
        "src/controller/schema/controller_output_converter.rs",
    ] {
        assert!(
            rels.iter().any(|r| r == anchor),
            "扫描面异常：{anchor} 未落在扫描集内（实得 {} 个 .rs），门禁失去意义",
            rels.len()
        );
    }

    let mut violations = Vec::new();
    for file in &files {
        let rel = rel_path(file);
        let src =
            fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            for forbidden in FORBIDDEN_IN_DUPLEX {
                if line.contains(forbidden) {
                    violations.push(format!("{rel}:{lineno}: {line}"));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "双工模块或共享组件直接引用了其他 Agent 实现、Runner 或远程传输栈（{} 处；\
         禁 {:?}）：\n{}",
        violations.len(),
        FORBIDDEN_IN_DUPLEX,
        violations.join("\n")
    );
}

/// 内核只有一套会话入口，语音分段与设备工具不另起轮询循环。
#[test]
fn duplex_runtime_must_use_the_session_engine() {
    let root = manifest().join("src");
    for dir in ["duplexagent", "duplex_host", "duplex", "protocol"] {
        assert!(!root.join(dir).exists(), "重复的双工模块目录 {dir}");
    }
    let mut files = Vec::new();
    for dir in ["duplex/agent", "duplex/voice", "duplex/host"] {
        rust_files(&root.join("duplex_agent").join(dir), &mut files);
    }
    let mut engines = Vec::new();
    for file in files {
        if file.ends_with("tests.rs") {
            continue;
        }
        let src = fs::read_to_string(&file).unwrap();
        for (lineno, line) in code_lines(&src) {
            if line.contains("SessionEngine::start") {
                engines.push(rel_path(&file));
            }
            assert!(
                !line.contains("schedule_interval")
                    && !line.contains("time::interval(")
                    && !line.contains("submit_observed")
                    && !line.contains("submit_if_active"),
                "轮次应由事件驱动，见 {}:{lineno}",
                rel_path(&file)
            );
        }
    }
    assert_eq!(engines, ["src/duplex_agent/duplex/agent/mod.rs"]);
}
