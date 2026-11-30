//! 架构门禁：`controller`（第 3 层）的层界（见
//! `docs/architecture/ARCHITECTURE.zh.md` 的按模块依赖表和明确允许的例外）。
//!
//! 来历：2026-09-30 规则一修订把 `controller` 归入第 3 层后，规则检查命中
//! `controller → react_agent` 上行 ×10（§5 #9）——它同时有反向的
//! `react_agent → controller` ×7（下行，本就合法），构成**成对类型环**。该环由
//! 上游 Java 包结构决定：`agent_base::agent_card::AgentCard`（Java
//! `singleagent.schema`）命名 `controller::task::TaskStatus`，而 `controller` 的
//! 任务执行器就地**自建** `ReActAgent`/`ReActConfig` 并读 `AgentCard` /
//! `BaseAbilityManager`。2026-10-08（第二轮第 7 项）收编为**成对例外**：
//! `controller ↔ agent_base` 互引合法，但 agent 侧**只到白名单两型**
//! （本文件的白名单），且 `controller` 对其余一切上层照旧禁名。
//! 2026-11-01（C05a）：执行器迁入 `react_agent` 后，`controller` 对
//! `crate::react_agent` 零命名，白名单由四型收窄为两型。
//!
//! 为什么是源码扫描：这些上行边在本 crate 内照样编得过（模块环允许），只违反分层
//! 约定——所以用 grep 式门禁拦在提交前。写法镜像 `tests/arch_graph_independence.rs`：
//! 整行注释跳过、行尾注释剥掉、首个 `#[cfg(test)]` 起停止（门禁考察**生产代码**）。

use std::fs;
use std::path::{Path, PathBuf};

/// `controller` 不得命名的路径（见架构文档的按模块依赖表）。
const FORBIDDEN_IN_CONTROLLER: &[&str] = &[
    // 第 3 层同层：`controller` / `graph` / `operator` 三者平行、互不引用
    "crate::graph",
    "crate::operator",
    // 第 4 层：`agent_base` 走下面的白名单例外，其余一律禁名
    // （C05a 执行器迁走后 `controller` 对 `react_agent` 零命名；C06 模块门控后
    // `controller_agent`（`controller` 的 BaseAgent 适配器）亦在上层，禁其回指）
    "crate::react_agent",
    "crate::controller_agent",
    "crate::duplexagent",
    "crate::multi_agent",
    "crate::workflow",
    // 第 4 层门面：`src/agents.rs` 是 agent 模块的公开视图，层位随其母模块；
    // 经门面引用同一类型面仍需先补规则（实测零命中）
    "crate::agents",
    // 第 5 层（入口与协议端点）
    "crate::a2a",
    "crate::runner",
    // 旁路与端口（规则二 / 规则三 / 规则四之二）
    "crate::remote_agent_access",
    "crate::global_resource_registry",
    // 端口两个视图的旧名 re-export 别名（路径不变、语义不变）
    "crate::global_tool_registry",
    "crate::global_model_registry",
    "crate::multi_agent_bridge",
    // 范围外外部代码仓
    "crate::jiuwen_",
];

/// §3 注记的成对例外白名单：`controller` 里允许出现的 `agent_base` 类型
/// （2026-10-08 #9 收编；2026-11-01 C04b/C05a 后实测收窄为**两型**）：
/// `ReActAgent` / `ReActConfig` 的引用随 `ReactTaskExecutor` 迁入 `react_agent`
/// （C05a）而整体离开 `controller`，故从白名单删除。
const AGENT_BASE_WHITELIST: &[&str] = &["BaseAbilityManager", "AgentCard"];

/// 白名单作用的第 4 层模块路径。C05a 后 `controller` 对 `crate::react_agent`
/// 零命名（执行器迁走），白名单只守 `agent_base`。
const AGENT_SIDE_MODULES: &[&str] = &["crate::agent_base"];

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

/// 去掉注释后的代码行（`//`/`//!`/`///` 开头整行跳过；行尾注释剥掉），并在首个
/// `#[cfg(test)]` 处停止——门禁只考察**生产代码**的依赖，散文与用例不触发它。
/// 与 `arch_store_layers.rs` 同款。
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

/// `controller/**` 不得命名第 3 层同层（`graph` / `operator`）与第 4 层及以上；
/// `agent_base` 只到白名单两型（§3 注记的成对例外）。
#[test]
fn controller_must_not_depend_on_upper_layers() {
    let dir = manifest().join("src/controller");
    let mut files = Vec::new();
    rust_files(&dir, &mut files);
    assert!(
        !files.is_empty(),
        "扫描面为空：{} 下没有 .rs 文件",
        dir.display()
    );

    let mut violations = Vec::new();
    for file in &files {
        let src =
            fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            for forbidden in FORBIDDEN_IN_CONTROLLER {
                if line.contains(forbidden) {
                    violations.push(format!("{}:{lineno}: {}", file.display(), line.trim()));
                }
            }
            if AGENT_SIDE_MODULES.iter().any(|m| line.contains(m))
                && !AGENT_BASE_WHITELIST.iter().any(|t| line.contains(t))
            {
                violations.push(format!(
                    "{}:{lineno}: {}  <- agent 侧例外只到 {}",
                    file.display(),
                    line.trim(),
                    AGENT_BASE_WHITELIST.join(" / ")
                ));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "controller 命名了被禁的上层（架构文档依赖规则，{} 处）：\n{}\n\
         任务执行所需的 agent 面只有明确例外中的两型；其余诉求先补规则再动代码。",
        violations.len(),
        violations.join("\n")
    );
}

/// 门禁自检：扫描面覆盖 `controller`，且黑名单与白名单确实在起作用
/// （含注释跳过与 `#[cfg(test)]` 截断）。
#[test]
fn the_scan_actually_covers_the_controller_module() {
    let mut files = Vec::new();
    rust_files(&manifest().join("src/controller"), &mut files);
    assert!(
        files.iter().any(|f| f.ends_with("src/controller/mod.rs")),
        "扫描面缺 controller/mod.rs 门面"
    );
    assert!(
        files.len() > 10,
        "扫描面只有 {} 个文件，src/controller/** 未覆盖：{files:?}",
        files.len()
    );

    // 造被禁代码，必须被判违例；整行注释必须被跳过。
    let banned = code_lines("use crate::graph::Graph;\n// use crate::workflow::x;\n");
    assert_eq!(banned.len(), 1, "整行注释应被跳过");
    assert!(banned[0].1.contains("crate::graph"));

    // `#[cfg(test)]` 之后不再扫描。
    let gated =
        code_lines("use crate::session::Session;\n#[cfg(test)]\nmod tests {\n    use crate::runner::Runner;\n}\n");
    assert_eq!(gated.len(), 1, "#[cfg(test)] 起应停止扫描");

    // 白名单两型必须覆盖实测的两条 `use` 路径（换行前的类型名）。
    for line in [
        "use crate::agent_base::ability::BaseAbilityManager;",
        "use crate::agent_base::agent_card::AgentCard;",
    ] {
        assert!(
            AGENT_BASE_WHITELIST.iter().any(|t| line.contains(t)),
            "白名单未覆盖实测路径：{line}"
        );
    }
}
