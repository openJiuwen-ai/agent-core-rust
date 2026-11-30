//! 架构门禁：`skills` 模块的层位（方案 `jiuwen-core-agent基础能力抽取-方案与计划.md`
//! 修订六 / C03b）。
//! 架构约束见 `docs/architecture/ARCHITECTURE.zh.md`。
//!
//! 为什么是源码扫描而不是编译期检查：`use crate::react_agent::…` 这类上行边在本
//! crate 内**照样能编过**（模块环是允许的），它只违反分层约定——所以要用 grep 式的
//! 门禁把它拦在提交前。写法镜像 `tests/arch_graph_independence.rs`、
//! `tests/arch_controller_layers.rs`。
//!
//! 2026-11-01（C03b）：`skills` 从 agent 实现模块的 `skills.rs` 独立为**第 1 层**
//! 顶层模块（`src/skills/`）。它是知识/资产面（`SKILL.md` 注册表 + GitHub 拉取 +
//! 提示词文本），crate 内实际依赖只有 `common`（`BaseError` 桥接）；没有
//! `Tool::invoke`，因此**不是 `tools` 的成员**。整模块随一级刀 `skills` 出图
//! （无二级刀，只进 `full`，即仅 L2 与默认档）。
//!
//! 断言（两条）：
//! 1. `src/skills/**` 里出现的任何 `crate::<ident>`，`ident` 只能是 `skills`
//!    自身或 `common`——第 1 层只许下行。白名单而非黑名单：将来新增顶层模块时
//!    默认就是违例，必须回来改本文件。
//! 2. 门面 `src/agents.rs`（整个 agent 门面，跨多个模块，故不整体入白名单扫描）
//!    仍必须从 `crate::skills` 转发技能面——历史公开路径
//!    `openjiuwen_core::agents::skills::*` 不得断。

use std::fs;
use std::path::{Path, PathBuf};

/// 第 1 层 `skills` 允许命名的同仓模块。
const ALLOWED: &[&str] = &["skills", "common"];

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

/// 抽出一行里所有 `crate::<ident>` 的 `<ident>`。
fn crate_paths(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(pos) = rest.find("crate::") {
        let after = &rest[pos + "crate::".len()..];
        let ident: String = after
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if !ident.is_empty() {
            out.push(ident);
        }
        rest = after;
    }
    out
}

#[test]
fn skills_must_only_depend_on_lower_layers() {
    let mut files = Vec::new();
    rust_files(&manifest().join("src/skills"), &mut files);

    // 扫描面自检：目录若被搬走或改名，本断言不得静默通过——按**名字**锚定。
    let rels: Vec<String> = files
        .iter()
        .map(|f| {
            f.strip_prefix(manifest())
                .unwrap_or(f)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    for anchor in ["src/skills/mod.rs", "src/skills/skill_manager.rs"] {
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
        let src =
            fs::read_to_string(file).unwrap_or_else(|e| panic!("read {}: {e}", file.display()));
        for (lineno, line) in code_lines(&src) {
            for ident in crate_paths(&line) {
                if !ALLOWED.contains(&ident.as_str()) {
                    violations.push(format!("{rel}:{lineno}: crate::{ident}  <- {line}"));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "skills 依赖了第 2 层及以上（架构门禁：第 1 层依赖边界，{} 处；\
         只许 crate::{{{}}}）：\n{}",
        violations.len(),
        ALLOWED.join(", crate::"),
        violations.join("\n")
    );
}

/// 断言 2：门面仍从 `crate::skills` 转发（原 agent 实现模块下的 `skills`
/// 路径必须归零——C03b 已把该文件物理下沉）。
#[test]
fn facade_still_forwards_skills_from_new_module() {
    let path = manifest().join("src/agents.rs");
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    assert!(
        src.contains("pub use crate::skills::"),
        "src/agents.rs 不再从 crate::skills 转发技能面（公开路径 agents::skills 断裂）"
    );
    assert!(
        !src.contains("crate::react_agent::skills"),
        "src/agents.rs 仍在引用已下沉的原 agent 实现模块 skills 路径"
    );
}
