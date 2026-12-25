//! 架构门禁：multi_agent 批次的边界（方案 `jiuwen-core-multiagent-方案与计划.md`
//! §3.3 断言 1–4）。
//! 架构约束见 `docs/architecture/ARCHITECTURE.zh.md`。
//!
//! 为什么是源码扫描而不是编译期检查：`use crate::runner::…` 这类反向边在本
//! crate 内**照样能编过**（模块环是允许的），它只违反分层约定——所以要用
//! grep 式的门禁把它拦在提交前。写法镜像 `tests/arch_graph_independence.rs`。
//!
//! 覆盖（M02 起生效，M06/M07 落地对应文件后自动开始起作用）：
//! 1. `multi_agent/**` 不得出现 `crate::runner`；
//! 2. `session/agent_team.rs` 不得依赖第 3 层以上；
//! 3. **两个**端口文件（`global_resource_registry.rs`、`multi_agent_bridge.rs`）
//!    不得依赖第 4 层及以上——**例外（D9）**：A 类 agent 视图可命名
//!    `react_agent` 的 `AgentCard` / `AgentFactory` / `BaseAgent` 三型，其余
//!    `crate::react_agent` 出现即违例（B 类无例外）；
//! 4. 带内边的边界：`multi_agent/**` 可引用 `crate::react_agent` / `crate::agents`，
//!    但不得横向引用 `crate::duplexagent`；反向（`react_agent` / `duplexagent`
//!    引用 `crate::multi_agent`）同样禁止——即「带内只留一条边」。
//! 5. （2026-10-10 新增门禁）agent 侧（`react_agent/**` + `agent_base/**` +
//!    `controller_agent/**`）不得命名
//!    `crate::duplexagent`——例外仅 `src/agent_base/rail/agent_ref.rs` 整文件除名
//!    （其中的 `AgentRef::as_duplex_host_agent` 随 `duplex` feature 门控，
//!    粗口径扫描不剥 feature cfg）。
//! 6. （2026-10-11 新增门禁）agent 侧（`react_agent/**` + `agent_base/**` +
//!    `controller_agent/**`）+ `src/agents.rs`
//!    不得命名 `crate::remote_agent_access`——架构文档将该栈的消费方
//!    收窄为两个（`duplexagent` 两半都取 / `runner/server_adapter` 只取 `dmq`
//!    半边），`react_agent` 实测零命名并已从架构文档的允许依赖表移出；当前应零命中。

use std::fs;
use std::path::{Path, PathBuf};

/// `multi_agent` 及更低层不可被端口命名的路径（断言 3）。
const FORBIDDEN_IN_PORTS: &[&str] = &[
    "crate::multi_agent",
    "crate::runner",
    "crate::duplexagent",
    "crate::controller",
    "crate::workflow",
    "crate::graph",
    "crate::a2a",
    "crate::remote_agent_access",
    "crate::context",
    "crate::memory",
    "crate::jiuwen_",
];

/// D9 例外：端口里允许出现的 `react_agent` 类型（断言 3 的白名单）。
const SINGLE_AGENT_WHITELIST: &[&str] = &["AgentCard", "AgentFactory", "BaseAgent"];

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// 递归收集 `dir` 下的 `.rs` 文件；目录不存在时返回空表
/// （M06/M07 之前 `multi_agent/`、`session/agent_team.rs` 尚未落地）。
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

/// 去掉注释后的代码行（`//`/`//!`/`///` 开头整行跳过；行尾注释剥掉）。
/// 与 `arch_graph_independence.rs` 同款处理——门禁只考察**代码**依赖，
/// 讲规则的散文（含本文件自己的文档）不得触发它。
///
/// 另：文件末尾的 `#[cfg(test)]` 段落整体跳过——门禁考察的是**生产代码**的
/// 分层，用例为搭夹具命名 `crate::runner`（取 `ResourceMgr`）是允许的
/// （`lib.rs` 的分层说明同样写着 "cfg(test) 除外"）。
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

/// 断言 3：端口文件不依赖第 4 层及以上（D9 白名单之外）。
///
/// A 类（`global_resource_registry.rs`）的 agent 视图可命名三型；
/// B 类（`multi_agent_bridge.rs`）无例外——它只该命名 `session` 的 `Session`。
#[test]
fn ports_must_not_depend_on_upper_layers() {
    let mut violations = Vec::new();
    for rel in [
        "src/global_resource_registry.rs",
        "src/multi_agent_bridge.rs",
    ] {
        let path = manifest().join(rel);
        let src = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) => panic!("read {}: {e}", path.display()),
        };
        let whitelist: &[&str] = if rel.ends_with("multi_agent_bridge.rs") {
            &[]
        } else {
            SINGLE_AGENT_WHITELIST
        };
        for (lineno, line) in code_lines(&src) {
            for forbidden in FORBIDDEN_IN_PORTS {
                if line.contains(forbidden) {
                    violations.push(format!("{rel}:{lineno}: {line}"));
                }
            }
            // 2026-11-01（C04）：底座三型已搬进 `agent_base`；C05 改名后端口对
            // `crate::react_agent` 零命名，白名单只留 `agent_base`（收窄）。
            for module in ["crate::agent_base"] {
                if line.contains(module) && !whitelist.iter().any(|t| line.contains(t)) {
                    let note = if whitelist.is_empty() {
                        format!("本端口无 {module} 例外")
                    } else {
                        format!("{module} 例外只到 {}", whitelist.join(" / "))
                    };
                    violations.push(format!("{rel}:{lineno}: {line}  <- {note}"));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "端口依赖了上层（架构门禁：端口依赖边界，{} 处）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// 断言 1 + 4（正向）：`multi_agent/**` 不得回指 runner，不得横向连 duplexagent。
#[test]
fn multi_agent_must_not_reach_runner_or_duplexagent() {
    let dir = manifest().join("src/multi_agent");
    let mut files = Vec::new();
    rust_files(&dir, &mut files);
    if files.is_empty() {
        return; // M07 之前模块尚未落地
    }

    let mut violations = Vec::new();
    for file in &files {
        let src =
            fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            for forbidden in ["crate::runner", "crate::duplexagent"] {
                if line.contains(forbidden) {
                    violations.push(format!("{}:{lineno}: {line}", file.display()));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "multi_agent 出现被禁的依赖（架构门禁：Agent 编排依赖边界，{} 处）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// 断言 4（反向）：带内边不得反向外溢——`react_agent` /
/// `duplexagent` 不得引用 `crate::multi_agent`。
#[test]
fn intra_band_edge_must_not_leak_backwards() {
    let mut files = Vec::new();
    for dir in [
        "src/react_agent",
        "src/agent_base",
        "src/controller_agent",
        "src/duplexagent",
        "src/duplex",
        "src/foundation",
        "src/protocol",
    ] {
        rust_files(&manifest().join(dir), &mut files);
    }

    let mut violations = Vec::new();
    for file in &files {
        let src =
            fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            if line.contains("crate::multi_agent") {
                violations.push(format!("{}:{lineno}: {line}", file.display()));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "带内边反向外溢（架构门禁：Agent 编排允许边界，{} 处）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// 断言 5（2026-10-10 新增）：`react_agent` 不得命名
/// `crate::duplexagent`。
///
/// 第 4 层带内**反向**边此前**无任何门禁**——旧说明曾笼统写作“带内互引合法”，
/// 覆盖，故断言 4（只守 `crate::multi_agent`）与 `arch_*.rs` 其余各件都不拦它。
/// E 批（`54a5746`）把 4 处生产命中清成「3 处彻底消除 + 1 处随 `duplex_agent`
/// feature 门控」，本断言即那道边界。
///
/// **例外为文件级**（与远程访问门禁中的文件级例外采用相同方式）：
/// `src/agent_base/rail/agent_ref.rs`（C04 随底座搬到 `agent_base/rail/`，C04c 把
/// `rail/mod.rs` 拆成薄门面后例外面收窄到 `agent_ref.rs`，与架构文档一致）
/// 整文件除名——其中的
/// `AgentRef::as_duplex_host_agent` 及其唯一 override 随
/// `#[cfg(feature = "duplex_agent")]` 门控，而 `code_lines()` 只截 `#[cfg(test)]`、
/// 不剥 feature cfg。已知粗糙面：该文件内其余位置若出现 `crate::duplexagent`
/// 亦不会被拦（留白——P5 已把 `pub mod duplexagent;` 整模块门控，本文件的两处
/// 命中随之消失；cfg 感知门禁仍待后续需要时再做）。
#[test]
fn react_agent_must_not_name_duplexagent() {
    /// 例外：`AgentRef::as_duplex_host_agent` 的声明所在文件（见上）。
    /// 2026-11-01（C04）：rail 随底座搬到 `agent_base/rail/`，例外路径同步。
    const EXCEPTED: &[&str] = &["src/agent_base/rail/agent_ref.rs"];

    let mut files = Vec::new();
    for dir in ["src/react_agent", "src/agent_base", "src/controller_agent"] {
        rust_files(&manifest().join(dir), &mut files);
    }

    // 扫描面自检：目录若被搬走或改名，本断言不得静默通过——按**名字**锚定
    // 两个关键文件（E 批的主战场 `rail_writeback.rs` 与例外文件 `rail/agent_ref.rs`），
    // 比按数量锚定稳。
    let rels: Vec<String> = files
        .iter()
        .map(|f| {
            f.strip_prefix(manifest())
                .unwrap_or(f)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    for anchor in [
        "src/agent_base/rail_writeback.rs",
        "src/agent_base/rail/agent_ref.rs",
    ] {
        assert!(
            rels.iter().any(|r| r == anchor),
            "扫描面异常：{anchor} 未落在扫描集内（实得 {} 个 .rs），门禁失去意义",
            rels.len()
        );
    }

    let mut violations = Vec::new();
    for file in &files {
        let rel = file
            .strip_prefix(manifest())
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        if EXCEPTED.contains(&rel.as_str()) {
            continue;
        }
        let src =
            fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            if line.contains("crate::duplexagent") {
                violations.push(format!("{rel}:{lineno}: {line}"));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "react_agent 命名了 duplexagent（架构门禁：Agent 编排允许边界，{} 处；\
         例外仅 {}）：\n{}",
        violations.len(),
        EXCEPTED.join(" / "),
        violations.join("\n")
    );
}

/// 断言 6（2026-10-11 新增，2026-10-28 随架构评审改写）：agent 侧对
/// `crate::remote_agent_access` 的命名仅允许出现在 `agent_base/ability.rs`
/// 的远端派发分支——该分支整体挂 `a2a_remote` feature（架构文档"端口与
/// 远程访问"节：ReactAgent 与 duplexagent 同属编排层，A2A 能力以 react
/// 为主承载，agent 侧只消费 A2A 半边；`crate::a2a` 直连仍禁，由断言三把守）。
///
/// 门禁不剥 feature cfg（已知粗糙面）：`ability.rs` 整文件除名，其余文件
/// 出现引用仍会被拦。同类新接入须先更新架构文档和本门禁再动代码。
#[test]
fn react_agent_must_not_name_remote_agent_access() {
    // `a2a_remote` feature 下 `ability.rs` 承载远端派发分支，文件级除名。
    const EXCEPTED: &[&str] = &["src/agent_base/ability.rs"];

    let mut files = Vec::new();
    for dir in ["src/react_agent", "src/agent_base", "src/controller_agent"] {
        rust_files(&manifest().join(dir), &mut files);
    }
    // 门面文件是 agent 侧的对外别名，一并纳入扫描面。
    let facade = manifest().join("src/agents.rs");
    if facade.exists() {
        files.push(facade);
    }

    // 扫描面自检：目录若被搬走或改名，本断言不得静默通过——按**名字**锚定
    // （比按数量锚定稳）。
    let rels: Vec<String> = files
        .iter()
        .map(|f| {
            f.strip_prefix(manifest())
                .unwrap_or(f)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    for anchor in [
        "src/agent_base/ability.rs",
        "src/agent_base/base_agent.rs",
        "src/agents.rs",
    ] {
        assert!(
            rels.iter().any(|r| r == anchor),
            "扫描面异常：{anchor} 未落在扫描集内（实得 {} 个 .rs），门禁失去意义",
            rels.len()
        );
    }

    let mut violations = Vec::new();
    for file in &files {
        let rel = file
            .strip_prefix(manifest())
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        if EXCEPTED.contains(&rel.as_str()) {
            continue;
        }
        let src =
            fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            if line.contains("crate::remote_agent_access") {
                violations.push(format!("{rel}:{lineno}: {line}"));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "react_agent 命名了 remote_agent_access（架构门禁：远程访问边界，{} 处；\
         例外仅 {}）：\n{}",
        violations.len(),
        EXCEPTED.join(" / "),
        violations.join("\n")
    );
}

/// 断言 2：`session/agent_team.rs` 不得依赖第 3 层以上（controller / 第 4 层 /
/// runner / multi_agent / graph 等）。文件在 M06 落地前跳过。
#[test]
fn agent_team_session_must_not_depend_on_upper_layers() {
    let path = manifest().join("src/session/agent_team.rs");
    if !path.exists() {
        return; // M06 之前尚未落地
    }
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));

    let mut violations = Vec::new();
    for (lineno, line) in code_lines(&src) {
        for forbidden in [
            "crate::controller",
            "crate::react_agent",
            "crate::agent_base",
            "crate::duplexagent",
            "crate::multi_agent",
            "crate::runner",
            "crate::workflow",
            "crate::graph",
            "crate::a2a",
        ] {
            if line.contains(forbidden) {
                violations.push(format!("{}:{lineno}: {line}", path.display()));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "session/agent_team.rs 依赖了上层（架构门禁：会话层依赖边界，{} 处）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}
