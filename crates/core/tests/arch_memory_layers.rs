//! 架构门禁：memory 批次的分层边界（方案 `jiuwen-core-memory-rust化-方案与计划.md`
//! §3.3 断言 十~十三）。
//! 架构约束见 `docs/architecture/ARCHITECTURE.zh.md`。
//!
//! 为什么是源码扫描而不是编译期检查：`use crate::workflow::…` 这类**上行**边在
//! 本 crate 内照样能编过（模块环允许），它只违反分层约定——所以要用 grep 式的
//! 门禁把它拦在提交前。写法镜像 `tests/arch_multi_agent_layers.rs`。
//!
//! 覆盖（Y03 起生效；`memory/**` 随各 Y 提交长出更多文件，本门禁自动覆盖）：
//! - 断言十：`memory/**` 与 `memory.rs` 不得命名第 3 层及以上（黑名单）；另加
//!   `crate::jiuwen_`（架构文档规定的范围外模块边界）；
//! - 断言十一：memory 不得依赖 harness crate（源码无 `openjiuwen_harness`，
//!   且 `openjiuwen-core` 的 `Cargo.toml` 不列 `openjiuwen-harness` ——
//!   harness 依赖 core，反向引用成环）；
//! - 断言十二：memory 只允许命名 `{common, tools, models, store, plugin}`
//!   与自身（白名单，正向可读；`graph` 于 2026-10-08 移除——graph
//!   定为第 3 层；`plugin` 只给动态记忆插件适配器使用）；
//! - 断言十三：memory 不经端口取运行时单例（`global_*_registry` /
//!   `multi_agent_bridge`）。
//!
//! 同带边（memory 与 `session` / `context_engine` 互不引用）不在此
//! 文件中设断言：黑名单已含 `crate::session` / `crate::context`，反向
//! （`session` 命名 `crate::memory`）由既有 `arch_multi_agent_layers.rs` 的
//! `FORBIDDEN_IN_PORTS` 把守其端口，其余路径本批不改。

use std::fs;
use std::path::{Path, PathBuf};

/// 第 3 层及以上 + 同带模块（断言十）。
const FORBIDDEN_IN_MEMORY: &[&str] = &[
    "crate::session",
    "crate::context",
    "crate::controller",
    "crate::graph",
    "crate::workflow",
    "crate::react_agent",
    "crate::agent_base",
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

/// memory 允许命名的兄弟模块（断言十二；`graph` 于 2026-10-08 移除——graph
/// 定为第 3 层，第 2 层不得上行，实测 memory → graph 生产零命中）。
/// `plugin` 只给动态记忆插件适配器 `memory/external/plugin_provider.rs` 使用。
const ALLOWED_IN_MEMORY: &[&str] = &["common", "tools", "models", "store", "memory", "plugin"];

/// 断言十三：取运行时单例的端口路径。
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

/// `src/memory.rs` 与 `src/memory/**` —— 门禁的考察面。
fn memory_sources() -> Vec<PathBuf> {
    let mut files = vec![manifest().join("src/jiuwen-memory/compat/openjiuwen-core/src/memory.rs")];
    rust_files(&manifest().join("src/jiuwen-memory/compat/openjiuwen-core/src/memory"), &mut files);
    files
}

/// 去掉注释后的代码行（`//`/`//!`/`///` 开头整行跳过；行尾注释剥掉）。
/// 与 `arch_multi_agent_layers.rs` 同款处理——门禁只考察**代码**依赖，
/// 讲规则的散文（各文件头部的 mirror/divergence 说明）不得触发它。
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

/// 断言十：`memory/**` 与 `memory.rs` 不得命名第 3 层及以上（也不得命名同带的
/// `session` / `context_engine`——同层不互引）。
#[test]
fn memory_must_not_depend_on_upper_layers() {
    let mut violations = Vec::new();
    for file in memory_sources() {
        let src =
            fs::read_to_string(&file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            for forbidden in FORBIDDEN_IN_MEMORY {
                if line.contains(forbidden) {
                    violations.push(format!("{}:{lineno}: {line}", file.display()));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "memory 命名了上层（架构门禁：memory 依赖边界，{} 处）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// 断言十一：memory 不依赖 harness crate。两条都要成立——源码里没有
/// `openjiuwen_harness`（下划线形式），`Cargo.toml` 里没有 `openjiuwen-harness`
/// （连字符形式）。harness 依赖 core，反向引用会成环，故为硬边界。
#[test]
fn memory_must_not_depend_on_the_harness_crate() {
    let mut violations = Vec::new();
    for file in memory_sources() {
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
        "memory 依赖了 harness crate（架构门禁：memory 依赖边界，{} 处）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// 断言十二：memory 只命名 `{common, tools, models, store, plugin}` 与自身。
/// 白名单是**正向可读**的：新增一条合法边就必须显式改这里，改动因此可见
/// （黑名单只能证明"没踩列出的雷"）。
#[test]
fn memory_may_only_name_allowed_sibling_modules() {
    let mut violations = Vec::new();
    for file in memory_sources() {
        let src =
            fs::read_to_string(&file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            for root in crate_roots(&line) {
                if !ALLOWED_IN_MEMORY.contains(&root.as_str()) {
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
        "memory 命名了白名单外的 crate 模块（架构门禁：memory 允许依赖，期望 ⊆ {:?}，{} 处）：\n{}",
        ALLOWED_IN_MEMORY,
        violations.len(),
        violations.join("\n")
    );
}

/// 断言十三：memory 不经端口取运行时单例——单例由 `Runner::global()` 安装，
/// memory（L2）不该伸手（这也是 D6 去单例的另一面）。
#[test]
fn memory_must_not_reach_the_global_ports() {
    let mut violations = Vec::new();
    for file in memory_sources() {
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
        "memory 经端口取单例（架构门禁：memory 依赖边界，{} 处）：\n{}",
        violations.len(),
        violations.join("\n")
    );
}

/// 门禁自检：`memory_sources()` 必须真的看到模块（否则四条断言都是空转）。
/// 同时钉住扫描面——`memory.rs` 门面 + `memory/**` 至少各有一个文件。
#[test]
fn the_scan_actually_covers_the_memory_module() {
    let files = memory_sources();
    assert!(
        files.iter().any(|f| f.ends_with("src/memory.rs")),
        "扫描面缺 memory.rs 门面"
    );
    assert!(
        files.len() > 2,
        "扫描面只有 {} 个文件，memory/** 未覆盖：{files:?}",
        files.len()
    );
    // 注释剥离与黑名单确实在起作用：造一行被禁代码，必须被判违例。
    let banned = code_lines("use crate::workflow::Workflow;\n// use crate::runner::Runner;\n");
    assert_eq!(banned.len(), 1, "整行注释应被跳过");
    assert!(banned[0].1.contains("crate::workflow"));
    assert_eq!(
        crate_roots("let x = crate::store::kv::BaseKVStore;"),
        vec!["store"]
    );
    assert_eq!(crate_roots("// crate::runner"), vec!["runner"]);
    assert!(crate_roots("crate::query").contains(&"query".to_string()));
}

