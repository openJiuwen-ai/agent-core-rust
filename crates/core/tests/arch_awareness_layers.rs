//! 架构门禁：awareness 批次的分层边界（OpenSpec change
//! `2026-10-29-awareness-eca-migration` design D2/D10；规则文档 §4 awareness 行）。
//!
//! 为什么是源码扫描而不是编译期检查：`use crate::workflow::…` 这类**上行**边在
//! 单 crate 内照样能编过（模块环允许），它只违反分层约定——所以要 grep 式的
//! 门禁把它拦在提交前。写法镜像 `tests/arch_memory_layers.rs`。
//!
//! 覆盖（`awareness/**` 随各任务提交长出更多文件，本门禁自动覆盖）：
//! - awareness/** 与 awareness.rs 不得命名第 3 层及以上（黑名单），也不得命名
//!   同层的 session / context / memory（同层不互引，规则 §3）；另禁
//!   `crate::jiuwen_`（规则 §8 边界，与 `arch_memory_layers.rs` 同款）；
//! - awareness 不依赖 harness crate（core→harness 成环禁止）；
//! - awareness 的 crate 内白名单比同层兄弟**更窄**：仅 {common} + 自身
//!   （规则 §4 awareness 行——存储自含，领域表内聚 `trigger/store/sqlite/`，
//!   不经 `crate::store` 基座、不命名 `tools` / `models` / `sys_operation` /
//!   `plugin`）；
//! - awareness 不经端口取运行时单例（`global_*` / `multi_agent_bridge`）。

use std::fs;
use std::path::{Path, PathBuf};

/// 第 3 层及以上 + 同层兄弟 + `jiuwen_` + 端口（规则 §4 awareness 行）。
/// 与 `arch_memory_layers.rs` 的 `FORBIDDEN_IN_MEMORY` 同源，差异仅同层名单
/// （awareness 的兄弟是 session / context / memory）。
const FORBIDDEN_IN_AWARENESS: &[&str] = &[
    "crate::session",
    "crate::context",
    "crate::memory",
    "crate::controller",
    "crate::graph",
    "crate::workflow",
    "crate::single_agent",
    "crate::agents",
    "crate::duplexagent",
    "crate::multi_agent",
    "crate::runner",
    "crate::a2a",
    "crate::remote_agent_access",
    "crate::global_tool_registry",
    "crate::global_resource_registry",
    "crate::global_model_registry",
    "crate::multi_agent_bridge",
    "crate::jiuwen_",
];

/// awareness 允许命名的 crate 内模块（白名单，正向可读）。比同层兄弟窄：
/// 仅 common + 自身——存储自含（rusqlite 随 `awareness-sqlite` 刀），
/// 不命名 store / tools / models / sys_operation / plugin（§4 awareness 行）。
/// 将来若需第 1 层基建面，须先补规则文档（§7.3），再扩这里。
const ALLOWED_IN_AWARENESS: &[&str] = &["common", "awareness"];

/// 取运行时单例的端口路径。
const SINGLETON_PORTS: &[&str] = &[
    "crate::global_tool_registry",
    "crate::global_resource_registry",
    "crate::global_model_registry",
    "crate::multi_agent_bridge",
];

fn manifest() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// 递归收集 `dir` 下的 `.rs` 文件（目录不存在时返回空表）。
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

/// `src/awareness.rs` 与 `src/awareness/**` —— 门禁的考察面。
fn awareness_sources() -> Vec<PathBuf> {
    let mut files = vec![manifest().join("src/awareness.rs")];
    rust_files(&manifest().join("src/awareness"), &mut files);
    files
}

/// 去掉注释后的代码行（`//`/`//!`/`///` 开头整行跳过；行尾注释剥掉）。
/// 与 `arch_memory_layers.rs` 同款处理——门禁只考察**代码**依赖，
/// 讲规则的散文（文件头部的 Layering/Sourcing 说明）不得触发它。
///
/// 另：文件末尾的 `#[cfg(test)]` 段落整体跳过——门禁考察**生产代码**的分层；
/// 用例为搭夹具命名上层类型是允许的（`lib.rs` 的分层说明写着 "cfg(test) 除外"）。
/// 跳过的语义是"从首个 `#[cfg(test)]` 起不再扫描"，与本仓既有门禁同款；
/// 约定该段落位于文件末尾，故实际不会漏扫生产代码。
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

/// 一行代码里出现的 `crate::` 根名（`crate::common::schema` → `common`）。
fn crate_roots(line: &str) -> Vec<String> {
    let mut roots = Vec::new();
    let mut rest = line;
    while let Some(pos) = rest.find("crate::") {
        let after = &rest[pos + "crate::".len()..];
        let root: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let skip = root.len();
        if !root.is_empty() {
            roots.push(root);
        }
        // `after` 是 `rest` 的真后缀，故每轮都严格变短。
        rest = &after[skip..];
    }
    roots
}

/// awareness/** 与 awareness.rs 不得命名第 3 层及以上，也不得命名同层的
/// session / context / memory（同层不互引，规则 §3）。
#[test]
fn awareness_must_not_depend_on_upper_layers() {
    let mut violations = Vec::new();
    for file in awareness_sources() {
        let src =
            fs::read_to_string(&file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            for forbidden in FORBIDDEN_IN_AWARENESS {
                if line.contains(forbidden) {
                    violations.push(format!("{}:{lineno}: {line}", file.display()));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "awareness 命名了上层/同层（规则 §4 awareness 行，{} 处）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// awareness 不依赖 harness crate。两条都要成立——源码里没有
/// `openjiuwen_harness`（下划线形式），`Cargo.toml` 里没有 `openjiuwen-harness`
/// （连字符形式）。harness 依赖 core，反向引用会成环，故为硬边界。
#[test]
fn awareness_must_not_depend_on_the_harness_crate() {
    let mut violations = Vec::new();
    for file in awareness_sources() {
        let src =
            fs::read_to_string(&file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            if line.contains("openjiuwen_harness") || line.contains("openjiuwen-harness") {
                violations.push(format!("{}:{lineno}: {line}", file.display()));
            }
        }
    }

    let cargo = manifest().join("Cargo.toml");
    let cargo_src =
        fs::read_to_string(&cargo).unwrap_or_else(|e| panic!("read {}: {e}", cargo.display()));
    for (lineno, line) in cargo_src.lines().enumerate() {
        let code = line
            .split_once('#')
            .map(|(before, _)| before)
            .unwrap_or(line);
        if code.contains("openjiuwen-harness") {
            violations.push(format!("{}:{}: {line}", cargo.display(), lineno + 1));
        }
    }

    assert!(
        violations.is_empty(),
        "awareness 依赖了 harness crate（{} 处）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// awareness 只命名 {common} + 自身。白名单是**正向可读**的：新增一条合法边
/// 就必须显式改这里，改动因此可见（黑名单只能证明"没踩列出的雷"）。
#[test]
fn awareness_may_only_name_allowed_sibling_modules() {
    let mut violations = Vec::new();
    for file in awareness_sources() {
        let src =
            fs::read_to_string(&file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            for root in crate_roots(&line) {
                if !ALLOWED_IN_AWARENESS.contains(&root.as_str()) {
                    violations.push(format!(
                        "{}:{lineno}: crate::{root} <- {line}",
                        file.display()
                    ));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "awareness 命名了白名单外的 crate 模块（规则 §4 awareness 行，期望 ⊆ {:?}，{} 处）：\n{}",
        ALLOWED_IN_AWARENESS,
        violations.len(),
        violations.join("\n")
    );
}

/// awareness 不经端口取运行时单例——单例由 `Runner::global()` 安装，
/// awareness（L2）不该伸手。
#[test]
fn awareness_must_not_reach_the_global_ports() {
    let mut violations = Vec::new();
    for file in awareness_sources() {
        let src =
            fs::read_to_string(&file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            for port in SINGLETON_PORTS {
                if line.contains(port) {
                    violations.push(format!("{}:{lineno}: {line}", file.display()));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "awareness 经端口取单例（{} 处）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// 门禁自检：`awareness_sources()` 必须真的看到模块（否则四条断言都是空转）。
/// 当前批次（T02）只有 `awareness.rs` 门面；T03 起子模块落地后扫描面自动
/// 增长，无需回改本断言。同时验证注释剥离与根名提取确实在起作用。
#[test]
fn the_scan_actually_covers_the_awareness_module() {
    let files = awareness_sources();
    assert!(
        files.iter().any(|f| f.ends_with("src/awareness.rs")),
        "扫描面缺 awareness.rs 门面"
    );
    assert!(!files.is_empty(), "扫描面为空：{files:?}");
    // 注释剥离与黑名单确实在起作用：造一行被禁代码，必须被判违例。
    let banned = code_lines("use crate::workflow::Workflow;\n// use crate::runner::Runner;\n");
    assert_eq!(banned.len(), 1, "整行注释应被跳过");
    assert!(banned[0].1.contains("crate::workflow"));
    assert_eq!(
        crate_roots("let x = crate::common::schema::BaseCard;"),
        vec!["common"]
    );
    assert_eq!(crate_roots("// crate::runner"), vec!["runner"]);
    assert!(crate_roots("crate::query").contains(&"query".to_string()));
}
