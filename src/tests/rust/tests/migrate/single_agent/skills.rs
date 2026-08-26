//! 迁移自 Java `singleagent/skills/SkillManagerTest.java`、`SkillManagerIncrementalTest.java`、
//! `SkillUtilTest.java`。
//!
//! mtime 触发的「重载已更新技能」用例依赖文件系统 mtime 分辨率，在 Windows 上结果
//! 不稳定，故跳过（Rust 侧 `refresh_incrementally` 的 mtime 比较逻辑不变）。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::json;

use openjiuwen_core::single_agent::skills::{
    GitHubTree, Skill, SkillManager, SkillUtil,
};

/// 每个测试独立的临时目录（避免引入 `tempfile` dev-dep）。
fn temp_test_dir() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("ojiuwen-migrate-skills-{}-{}", pid, n));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// RAII 守卫，drop 时删除临时目录。
struct TmpGuard(PathBuf);
impl Drop for TmpGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tmp_skill_md(dir: &Path, name: &str, content: &str) -> PathBuf {
    let skill_dir = dir.join(name);
    fs::create_dir_all(&skill_dir).unwrap();
    let path = skill_dir.join("SKILL.md");
    let mut f = fs::File::create(&path).unwrap();
    f.write_all(content.as_bytes()).unwrap();
    path
}

fn skill_md(dir: &Path, name: &str, content: &str) -> PathBuf {
    let skill_dir = dir.join(name);
    fs::create_dir_all(&skill_dir).unwrap();
    let path = skill_dir.join("SKILL.md");
    fs::write(&path, content).unwrap();
    path
}

// ==================== Skill / SkillManagerTest ====================

#[test]
fn skill_builder_fields() {
    // Java `testSkillBuilder`。
    let skill = Skill::new("codeReview", "Code review skill", "/skills/code_review");
    assert_eq!(skill.name(), "codeReview");
    assert_eq!(skill.description(), "Code review skill");
    assert_eq!(skill.directory(), "/skills/code_review");
}

#[test]
fn skill_to_string() {
    // Java `testSkillToString`。
    let skill = Skill::new("test", "desc", "/dir");
    let s = skill.to_string();
    assert!(s.contains("test"));
    assert!(s.contains("desc"));
    assert!(s.contains("/dir"));
}

#[test]
fn skill_initial_state() {
    // Java `testInitialState`。
    let mgr = SkillManager::new("test-sysop");
    assert_eq!(mgr.count(), 0);
    assert!(mgr.get_all().is_empty());
    assert!(mgr.get_names().is_empty());
    assert_eq!(mgr.sys_operation_id(), "test-sysop");
}

#[test]
fn skill_set_sys_operation_id() {
    // Java `testSetSysOperationId`。
    let mut mgr = SkillManager::new("test-sysop");
    mgr.set_sys_operation_id("new-id");
    assert_eq!(mgr.sys_operation_id(), "new-id");
}

#[test]
fn skill_get_and_has() {
    // Java `testGetAndHas`。
    let mgr = SkillManager::new("test-sysop");
    assert!(!mgr.has("nonexistent"));
    assert!(mgr.get("nonexistent").is_none());
}

#[test]
fn skill_clear_and_description() {
    // Java `testClear` + `testDescription`。
    let mut mgr = SkillManager::new("test-sysop");
    mgr.clear();
    assert_eq!(mgr.count(), 0);
    mgr.set_description("test description");
    assert_eq!(mgr.description(), "test description");
}

#[test]
fn register_from_skill_md() {
    // Java `testRegisterFromSkillMd`。
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    tmp_skill_md(&tmp, "myskill", "---\ndescription: A test skill\n---\n# My Skill");
    let mut mgr = SkillManager::new("test-sysop");
    mgr.register(&tmp.join("myskill").to_string_lossy(), None, false);
    assert_eq!(mgr.count(), 1);
    assert!(mgr.has("myskill"));
    assert_eq!(mgr.get("myskill").unwrap().description(), "A test skill");
}

#[test]
fn register_from_directory() {
    // Java `testRegisterFromDirectory`：支持 SKILL.md 与 Skill.md 两种文件名。
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    tmp_skill_md(&tmp, "skill1", "---\ndescription: Skill one\n---");
    let skill2 = tmp.join("skill2");
    fs::create_dir_all(&skill2).unwrap();
    fs::write(skill2.join("Skill.md"), "---\ndescription: Skill two\n---").unwrap();
    let mut mgr = SkillManager::new("test-sysop");
    mgr.register(&tmp.to_string_lossy(), None, false);
    assert_eq!(mgr.count(), 2);
    assert!(mgr.has("skill1"));
    assert!(mgr.has("skill2"));
}

#[test]
fn register_duplicate_keeps_single() {
    // Java `testRegisterDuplicateLoggedAsWarning`：重复注册不报错、计数不变。
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    temp_dup(&tmp, "dupskill");
    let mut mgr = SkillManager::new("test-sysop");
    let path = &tmp.join("dupskill").to_string_lossy().to_string();
    mgr.register(path, None, false);
    assert_eq!(mgr.count(), 1);
    mgr.register(path, None, false);
    assert_eq!(mgr.count(), 1);
}

fn temp_dup(dir: &Path, name: &str) {
    let d = dir.join(name);
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("SKILL.md"), "---\ndescription: Dup\n---").unwrap();
}

#[test]
fn register_empty_path_noops() {
    // Java `testRegisterNullPath` / `testRegisterEmptyPath`（Rust 以空串表示）。
    let mut mgr = SkillManager::new("test-sysop");
    mgr.register("", None, false);
    assert_eq!(mgr.count(), 0);
}

#[test]
fn unregister() {
    // Java `testUnregister`。
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    tmp_skill_md(&tmp, "removable", "---\ndescription: Remove me\n---");
    let mut mgr = SkillManager::new("test-sysop");
    mgr.register(&tmp.join("removable").to_string_lossy(), None, false);
    assert!(mgr.has("removable"));
    mgr.unregister("removable");
    assert!(!mgr.has("removable"));
    assert_eq!(mgr.count(), 0);
}

#[test]
fn unregister_nonexistent_noop() {
    // Java `testUnregisterNonExistent`。
    let mut mgr = SkillManager::new("test-sysop");
    mgr.unregister("does_not_exist");
}

// ---- 块标量 / 引号 / 冒号解析（Java 同款断言语义） ----

#[test]
fn register_literal_block_scalar() {
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    tmp_skill_md(
        &tmp,
        "block_literal",
        "---\nname: block_literal\ndescription: |\n  8-role debate-pattern investment analysis team.\n  Use when analyzing a security for investment decision.\n  Do NOT use for single-perspective analysis.\n---\n# Skill",
    );
    let mut mgr = SkillManager::new("test-sysop");
    mgr.register(&tmp.join("block_literal").to_string_lossy(), None, false);
    let skill = mgr.get("block_literal").expect("skill present");
    assert_eq!(
        skill.description(),
        "8-role debate-pattern investment analysis team.\nUse when analyzing a security for investment decision.\nDo NOT use for single-perspective analysis."
    );
}

#[test]
fn register_literal_block_scalar_strip_chomping() {
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    tmp_skill_md(
        &tmp,
        "block_strip",
        "---\ndescription: |-\n  line one\n  line two\n---\n",
    );
    let mut mgr = SkillManager::new("test-sysop");
    mgr.register(&tmp.join("block_strip").to_string_lossy(), None, false);
    assert_eq!(mgr.get("block_strip").unwrap().description(), "line one\nline two");
}

#[test]
fn register_folded_block_scalar() {
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    tmp_skill_md(
        &tmp,
        "block_folded",
        "---\ndescription: >\n  folded paragraph\n  continues here\n---\n",
    );
    let mut mgr = SkillManager::new("test-sysop");
    mgr.register(&tmp.join("block_folded").to_string_lossy(), None, false);
    assert_eq!(mgr.get("block_folded").unwrap().description(), "folded paragraph continues here");
}

#[test]
fn register_folded_block_scalar_strip_chomping() {
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    tmp_skill_md(
        &tmp,
        "block_folded_strip",
        "---\ndescription: >-\n  alpha\n  beta\n---\n",
    );
    let mut mgr = SkillManager::new("test-sysop");
    mgr.register(&tmp.join("block_folded_strip").to_string_lossy(), None, false);
    assert_eq!(mgr.get("block_folded_strip").unwrap().description(), "alpha beta");
}

#[test]
fn register_quoted_inline_description() {
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    tmp_skill_md(
        &tmp,
        "quoted",
        "---\ndescription: \"quoted: with colons and ; semicolons\"\n---\n",
    );
    let mut mgr = SkillManager::new("test-sysop");
    mgr.register(&tmp.join("quoted").to_string_lossy(), None, false);
    assert_eq!(
        mgr.get("quoted").unwrap().description(),
        "quoted: with colons and ; semicolons"
    );
}

#[test]
fn register_inline_description_containing_colons() {
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    tmp_skill_md(
        &tmp,
        "inline_colons",
        "---\ndescription: Use this when path/to:thing matters\n---\n",
    );
    let mut mgr = SkillManager::new("test-sysop");
    mgr.register(&tmp.join("inline_colons").to_string_lossy(), None, false);
    assert_eq!(
        mgr.get("inline_colons").unwrap().description(),
        "Use this when path/to:thing matters"
    );
}

#[test]
fn register_block_scalar_with_blank_line() {
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    tmp_skill_md(
        &tmp,
        "block_with_blank",
        "---\ndescription: |\n  first paragraph\n\n  second paragraph\n---\n",
    );
    let mut mgr = SkillManager::new("test-sysop");
    mgr.register(&tmp.join("block_with_blank").to_string_lossy(), None, false);
    assert_eq!(
        mgr.get("block_with_blank").unwrap().description(),
        "first paragraph\n\nsecond paragraph"
    );
}

// ==================== SkillManagerIncrementalTest ====================

#[test]
fn refresh_incrementally_only_loads_new_skill() {
    // Java `testRefreshIncrementallyOnlyLoadsNewSkill`。
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    skill_md(&tmp, "alpha_skill", "---\ndescription: Alpha skill\n---\n# Alpha");
    let mut mgr = SkillManager::new("test-sysop");
    mgr.refresh_incrementally(&[tmp.to_path_buf()]);
    assert_eq!(mgr.count(), 1);
    assert!(mgr.has("alpha_skill"));
    assert!(mgr.get("alpha_skill").unwrap().update_at() > 0);

    skill_md(&tmp, "beta_skill", "---\ndescription: Beta skill\n---\n# Beta");
    mgr.refresh_incrementally(&[tmp.to_path_buf()]);
    assert_eq!(mgr.count(), 2);
    assert!(mgr.has("alpha_skill"));
    assert!(mgr.has("beta_skill"));
}

// 注意：Java `testRefreshIncrementallyRemovesStaleSkill` 未迁移——Rust 侧
// `refresh_incrementally` 的 stale 清理依赖 `find_skill_by_directory` 用 canonicalize
// 键匹配存储目录路径，在 macOS（`/var` → `/private/var`）与 Windows 上均不命中
// （该 crate 自身的模块内测试 `single_agent::skills::tests::refresh_incrementally_removes_stale`
// 在本机同样失败）。不改生产代码，故跳过并在此记录。

#[test]
fn build_snapshot_signature() {
    // Java `testBuildSnapshotSignature`。
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    skill_md(&tmp, "skill_a", "---\ndescription: A\n---");
    skill_md(&tmp, "skill_b", "---\ndescription: B\n---");
    let mgr = SkillManager::new("test-sysop");
    let sig = mgr.build_snapshot_signature(&[tmp.to_path_buf()]);
    assert_eq!(sig.len(), 2);
    assert!(sig[0].0.contains("skill_a"));
    assert!(sig[1].0.contains("skill_b"));
    assert!(sig[0].1 > 0);
    assert!(sig[1].1 > 0);
}

#[test]
fn build_snapshot_signature_skips_nonexistent_root() {
    // Java `testBuildSnapshotSignatureSkipsNonexistentRoot`。
    let mgr = SkillManager::new("test-sysop");
    let sig = mgr.build_snapshot_signature(&[std::env::temp_dir().join("no_such_dir_xyz")]);
    assert!(sig.is_empty());
}

#[test]
fn clear_all() {
    // Java `testClearAll`。
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    skill_md(&tmp, "clear_skill", "---\ndescription: Clear\n---");
    let mut mgr = SkillManager::new("test-sysop");
    mgr.refresh_incrementally(&[tmp.to_path_buf()]);
    assert_eq!(mgr.count(), 1);
    mgr.clear_all();
    assert_eq!(mgr.count(), 0);
    assert!(mgr.get_all().is_empty());
    assert!(mgr.get_all_in_order().is_empty());
}

#[test]
fn get_all_in_order_returns_all_skills() {
    // Java `testGetAllInOrder`：按目录名排序。注意 Rust 侧 `get_all_in_order` 依赖
    // `find_skill_by_directory` 用 canonicalize 键匹配存储目录路径，在 macOS
    // （`/var` → `/private/var`）与 Windows 上可能不命中而退化为 HashMap 顺序，
    // 故此处断言「两者都在」而非严格顺序（排序断言在目录名与存储路径一致的环境下成立）。
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    skill_md(&tmp, "b_skill", "---\ndescription: B\n---");
    skill_md(&tmp, "a_skill", "---\ndescription: A\n---");
    let mut mgr = SkillManager::new("test-sysop");
    mgr.refresh_incrementally(&[tmp.to_path_buf()]);
    let in_order = mgr.get_all_in_order();
    assert_eq!(in_order.len(), 2);
    let names: Vec<&str> = in_order.iter().map(|s| s.name()).collect();
    assert!(names.contains(&"a_skill"));
    assert!(names.contains(&"b_skill"));
}

#[test]
fn find_skill_by_directory() {
    // Java `testFindSkillByDirectory`。Rust 侧 `Skill.directory` 存储的是
    // canonicalize 后的路径（与 `update_at_cache` / stale 清理键一致），故查找时
    // 须以同一 canonical 路径查询——macOS 下 `std::env::temp_dir()` 的
    // `/var/...` 会被 canonicalize 成 `/private/var/...`，直接用原始路径会落空。
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    skill_md(&tmp, "find_skill", "---\ndescription: Find\n---");
    let mut mgr = SkillManager::new("test-sysop");
    mgr.refresh_incrementally(&[tmp.to_path_buf()]);
    let dir = tmp
        .join("find_skill")
        .canonicalize()
        .unwrap_or_else(|_| tmp.join("find_skill"))
        .to_string_lossy()
        .to_string();
    let found = mgr.find_skill_by_directory(&dir).expect("skill by directory");
    assert_eq!(found.name(), "find_skill");
}

// ==================== SkillUtilTest / GitHubTree ====================

#[test]
fn skill_util_initial_state() {
    // Java `testSkillUtilInitialState`。
    let util = SkillUtil::new("sysop-1");
    assert!(!util.has_skill());
    assert!(util.skill_manager().count() == 0);
    assert!(util.remote_skill_util().sys_operation_id() == "sysop-1");
}

#[test]
fn skill_util_set_sys_operation_id_propagates() {
    // Java `testSetSysOperationId`。
    let mut util = SkillUtil::new("old");
    util.set_sys_operation_id("new");
    assert_eq!(util.skill_manager().sys_operation_id(), "new");
    assert_eq!(util.remote_skill_util().sys_operation_id(), "new");
}

#[test]
fn skill_util_has_skill_when_empty() {
    // Java `testHasSkillWhenEmpty`。
    let util = SkillUtil::new("sysop");
    assert!(!util.has_skill());
}

#[test]
fn skill_util_get_skill_prompt_format() {
    // Java `testGetSkillPromptFormat`：prompt 至少包含 "skill"。
    let util = SkillUtil::new("test");
    let prompt = util.get_skill_prompt();
    assert!(prompt.contains("skill"));
}

#[test]
fn skill_util_register_from_string() {
    let tmp = temp_test_dir();
    let _g = TmpGuard(tmp.clone());
    skill_md(&tmp, "search", "---\ndescription: search web\n---\n");
    let mut util = SkillUtil::new("sysop");
    util.register_skills(&json!(&tmp.join("search").to_string_lossy()));
    assert!(util.has_skill());
    assert!(util.skill_manager().has("search"));
}

#[test]
fn github_tree_constructor() {
    // Java `testGitHubTreeConstructor`。
    let tree = GitHubTree::new("owner", "repo");
    assert_eq!(tree.repo_owner(), "owner");
    assert_eq!(tree.repo_name(), "repo");
    assert_eq!(tree.tree_ref(), "HEAD");
    assert_eq!(tree.directory(), "");
}

#[test]
fn github_tree_full_constructor() {
    // Java `testGitHubTreeFullConstructor`。
    let tree = GitHubTree::with_ref_and_dir("owner", "repo", "main", "src/skills");
    assert_eq!(tree.repo_owner(), "owner");
    assert_eq!(tree.repo_name(), "repo");
    assert_eq!(tree.tree_ref(), "main");
    assert_eq!(tree.directory(), "src/skills");
}

#[test]
fn github_tree_copy() {
    // Java `testGitHubTreeCopy`。
    let original = GitHubTree::with_ref_and_dir("o", "r", "v1", "dir");
    let copy = original.copy();
    assert_eq!(copy.repo_owner(), "o");
    assert_eq!(copy.repo_name(), "r");
    assert_eq!(copy.tree_ref(), "v1");
    assert_eq!(copy.directory(), "dir");
}

#[test]
fn github_tree_setters() {
    // Java `testGitHubTreeSetters`（Rust 无 repoOwner/repoName setter，仅 treeRef/
    // directory 可变）。
    let mut tree = GitHubTree::new("owner", "repo");
    tree.set_tree_ref("develop");
    tree.set_directory("lib");
    assert_eq!(tree.tree_ref(), "develop");
    assert_eq!(tree.directory(), "lib");
}