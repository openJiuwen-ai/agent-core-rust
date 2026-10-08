//! 架构门禁：`store` 的第 1 层边界（规则 `jiuwen-core-openjiuwen-core-structure-rules.md`
//! §6 断言一）。
//!
//! 为什么是源码扫描：`use crate::memory::…` 这类**上行**边在本 crate 内照样编得过
//! （模块环允许），只违反分层约定——所以用 grep 式门禁拦在提交前。写法镜像
//! `tests/arch_memory_layers.rs` / `tests/arch_multi_agent_layers.rs`。
//!
//! 覆盖（W 批 2026-10-05 起生效）：
//! - 断言一：`store/**` 与 `store.rs` 不得命名第 2 层及以上（黑名单）。此前该断言
//!   只有 bash 口径，且黑名单**漏了 `memory`**——存储面归位后 `store` 命名
//!   `crate::memory` 的诱惑真实存在（七个面刚从 `memory/storage/` 搬来），故补入
//!   `memory` 与 `multi_agent_bridge` 并机器化。
//! - 断言一·白名单：`store` 只允许命名 `{common, models, store}`（规则 §4：
//!   第 1 层基建只依赖 `common` + `models`）。`graph` 于 2026-10-08 从白名单
//!   移除——graph-store 面下沉到 `store::checkpoint` 后，`store → graph` 生产
//!   引用归零（规则 §3 注记里"`store → graph` 合法"那条同日作废）。
//! - 边界：不得命名 `crate::jiuwen_`（范围外外部代码仓）。
//!
//! `#[cfg(test)]` 段落整体跳过（`code_lines` 从首个 `#[cfg(test)]` 起停止扫描）——
//! 门禁考察**生产代码**。`store/checkpoint/**` 的 12 处测试内 `crate::session` 引用
//! 是规则 §5 已登记的现状（#7，test-gated，维持"生产零"口径），故不入违例。

use std::fs;
use std::path::{Path, PathBuf};

/// 第 2 层及以上（断言一，2026-10-05 补 `memory` / `multi_agent_bridge`）。
const FORBIDDEN_IN_STORE: &[&str] = &[
    "crate::session",
    "crate::context",
    "crate::memory",
    "crate::controller",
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

/// `store` 允许命名的兄弟模块（规则 §4 第 1 层行；`graph` 2026-10-08 移除）。
const ALLOWED_IN_STORE: &[&str] = &["common", "models", "store"];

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

/// `src/store.rs` 与 `src/store/**` —— 门禁的考察面。
fn store_sources() -> Vec<PathBuf> {
    let mut files = vec![manifest().join("src/store.rs")];
    rust_files(&manifest().join("src/store"), &mut files);
    files
}

/// 去掉注释后的代码行（`//`/`//!`/`///` 开头整行跳过；行尾注释剥掉），并在首个
/// `#[cfg(test)]` 处停止——门禁只考察**生产代码**的依赖，散文与用例不触发它。
/// 与 `arch_memory_layers.rs` 同款。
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

/// 一行代码里出现的 `crate::` 根名（`crate::store::kv` → `store`）。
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

/// 断言一：`store/**` 与 `store.rs` 不得命名第 2 层及以上，也不得命名范围外的
/// `jiuwen-` 目录。这是"存储基座"成立的机器保证——面与实现都在这里，谁都不许
/// 往上够。
#[test]
fn store_must_not_depend_on_upper_layers() {
    let mut violations = Vec::new();
    for file in store_sources() {
        let src =
            fs::read_to_string(&file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            for forbidden in FORBIDDEN_IN_STORE {
                if line.contains(forbidden) {
                    violations.push(format!("{}:{lineno}: {line}", file.display()));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "store 命名了上层（规则 §6 断言一，{} 处）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// 断言一·白名单：`store` 只命名 `{common, models, graph, store}`。白名单是
/// **正向可读**的——新增一条合法边必须显式改这里，改动因此可见。
#[test]
fn store_may_only_name_allowed_sibling_modules() {
    let mut violations = Vec::new();
    for file in store_sources() {
        let src =
            fs::read_to_string(&file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            for root in crate_roots(&line) {
                if !ALLOWED_IN_STORE.contains(&root.as_str()) {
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
        "store 命名了白名单外的 crate 模块（规则 §4，期望 ⊆ {:?}，{} 处）：\n{}",
        ALLOWED_IN_STORE,
        violations.len(),
        violations.join("\n")
    );
}

/// 门禁自检：扫描面必须真的覆盖 `store`，且黑名单/白名单确实在起作用。
#[test]
fn the_scan_actually_covers_the_store_module() {
    let files = store_sources();
    assert!(
        files.iter().any(|f| f.ends_with("src/store.rs")),
        "扫描面缺 store.rs 门面"
    );
    assert!(
        files.len() > 2,
        "扫描面只有 {} 个文件，store/** 未覆盖：{files:?}",
        files.len()
    );

    // 造被禁代码，必须被判违例；整行注释必须被跳过。
    let banned =
        code_lines("use crate::memory::lite::WorkspaceView;\n// use crate::session::Session;\n");
    assert_eq!(banned.len(), 1, "整行注释应被跳过");
    assert!(banned[0].1.contains("crate::memory"));

    // 白名单根名解析。
    assert_eq!(
        crate_roots("let x = crate::store::kv::BaseKVStore;"),
        vec!["store"]
    );
    assert_eq!(
        crate_roots("use crate::models::message::BaseMessage;"),
        vec!["models"]
    );
    assert_eq!(crate_roots("// crate::runner"), vec!["runner"]);
}
