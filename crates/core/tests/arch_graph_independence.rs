//! 架构门禁：`graph`（第 3 层）不得依赖**第 3 层及以上**（规则
//! `jiuwen-core-openjiuwen-core-structure-rules.md` §4 `graph` 行）。
//!
//! 来历：本门禁原为「`graph` 不得依赖 `workflow`」的**单边**守护——上游 Python 树有
//! `graph -> workflow` 反向边（4 文件，皆为薄引用：`ComponentAbility` 枚举、流拓扑
//! 用的 `WorkflowSpec`、`visualization/drawable.py` 的函数内延迟 import）。Rust 侧在
//! **定义期就把环设计掉**：`ComponentAbility` / `CompIOConfig` 落 `crate::graph::io`，
//! workflow 侧拓扑经 `StreamTopology` trait 抵达 graph。
//!
//! 2026-10-08（graph-store 面下沉 + β 倒置，步 3）扩面：graph 既然定为第 3 层，守的
//! 就不止 `workflow` 一条边，而是**整条层界**——`controller`（同层）与第 4/5 层、
//! 以及三个旁路/端口模块，graph 一律不得命名。判据见
//! 《jiuwen-core-graph-workflow层位判定-分析》§5.4 步 3。
//!
//! 为什么是源码扫描：`use crate::workflow::…` 这条**上行**边在本 crate 内照样编得过
//! （模块环允许），只违反分层约定——所以用 grep 式门禁拦在提交前。写法镜像
//! `tests/arch_store_layers.rs`：整行注释跳过、行尾注释剥掉、`#[cfg(test)]` 起停止
//! （门禁考察**生产代码**）。
//!
//! 2026-10-08（第二轮第 6 项）三者定层后按层位取舍：`operator` 定**第 3 层**
//! （同层，故列入黑名单）；`sys_operation` / `plugin` 定**第 1 层**（下行合法，
//! graph 命名它们不算违例，故**不列**——它们和 `tools` / `models` / `store` 同层，
//! 出现在这里才是违反同层互引，由各自的门禁把守）。

use std::fs;
use std::path::{Path, PathBuf};

/// 第 3 层及以上 + 旁路/端口模块 + 范围外目录（规则 §4 `graph` 行；2026-10-08 扩面）。
const FORBIDDEN_IN_GRAPH: &[&str] = &[
    // 第 3 层（同层，graph 侧不得回指）：controller 与本轮定层的 operator
    "crate::controller",
    "crate::operator",
    // 第 3 层以上的 `workflow`（本轮扩面保留的原单边守护）
    "crate::workflow",
    // 第 4 层（agent 编排带）
    "crate::duplexagent",
    "crate::single_agent",
    "crate::multi_agent",
    // 第 4 层门面：`src/agents.rs` 是 `single_agent` 的公开视图（`lib.rs` 的
    // `pub mod agents;`），层位随其母模块。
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

/// `src/graph.rs`（若有）与 `src/graph/**` —— 门禁的考察面。
fn graph_sources() -> Vec<PathBuf> {
    let mut files = Vec::new();
    let facade = manifest().join("src/graph.rs");
    if facade.is_file() {
        files.push(facade);
    }
    rust_files(&manifest().join("src/graph"), &mut files);
    files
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

/// `graph/**` 不得命名第 3 层及以上：`use crate::workflow::…`、`crate::a2a::x`、
/// `crate::jiuwen_…` 全在内。`src/graph/mod.rs` 里的 `super::X` 也解到 crate 根，
/// 故一并按 `crate::X` 口径命中。
#[test]
fn graph_must_not_depend_on_upper_layers() {
    let files = graph_sources();
    assert!(
        !files.is_empty(),
        "扫描面为空：{} 下没有 .rs 文件",
        manifest().join("src/graph").display()
    );

    let mut violations = Vec::new();
    for file in &files {
        let src =
            fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        // 仅 `src/graph/mod.rs` 的 `super::` 解到 crate 根（其余文件解到 `crate::graph`）。
        let super_is_crate_root = file.file_name().is_some_and(|n| n == "mod.rs")
            && file.parent().is_some_and(|p| p.ends_with("src/graph"));
        for (lineno, line) in code_lines(&src) {
            for forbidden in FORBIDDEN_IN_GRAPH {
                let hit = line.contains(forbidden)
                    || (super_is_crate_root && line.contains(&forbidden.replacen("crate::", "super::", 1)));
                if hit {
                    violations.push(format!("{}:{lineno}: {}", file.display(), line.trim()));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "graph 命名了第 3 层及以上（规则 §4 `graph` 行，{} 处）：\n{}\n\
         共享执行面类型应落 `crate::graph::io`；流拓扑经 `StreamTopology` trait 抵达 \
         graph。见《jiuwen-core-graph-workflow层位判定-分析》§5.4 步 3。",
        violations.len(),
        violations.join("\n")
    );
}

/// 门禁自检：扫描面覆盖 `graph`，且黑名单确实在起作用（含注释跳过与 `#[cfg(test)]` 截断）。
#[test]
fn the_scan_actually_covers_the_graph_module() {
    let files = graph_sources();
    assert!(
        files.iter().any(|f| f.ends_with("src/graph/mod.rs")),
        "扫描面缺 graph/mod.rs 门面"
    );
    assert!(
        files.iter().any(|f| f.ends_with("src/graph/vertex.rs")),
        "扫描面缺 vertex.rs"
    );
    assert!(
        files.len() > 10,
        "扫描面只有 {} 个文件，src/graph/** 未覆盖：{files:?}",
        files.len()
    );

    // 造被禁代码，必须被判违例；整行注释必须被跳过。
    let banned = code_lines("use crate::workflow::WorkflowSpec;\n// use crate::workflow::x;\n");
    assert_eq!(banned.len(), 1, "整行注释应被跳过");
    assert!(banned[0].1.contains("crate::workflow"));

    // `#[cfg(test)]` 之后不再扫描。
    let gated = code_lines("use crate::graph::io::ComponentAbility;\n#[cfg(test)]\nmod tests {\n    use crate::single_agent::x;\n}\n");
    assert_eq!(gated.len(), 1, "#[cfg(test)] 起应停止扫描");
}
