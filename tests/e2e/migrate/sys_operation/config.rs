//! 迁移自 Java `config/LocalWorkConfigTest.java`（work_dir 部分）。
//!
//! Java `LocalWorkConfig` 含 `workDir` 与 `shellAllowlist`；Rust 的
//! `LocalWorkConfig` 仅含 `work_dir`（无 shell 白名单），故只迁移 work_dir
//! 相关语义，allowlist 用例跳过（详见 `mod.rs`）。

// —— 2026-10-11（C02 门面收窄）：子模块转 `pub(crate)`，改为根平铺路径 ——
use openjiuwen_core::sys_operation::LocalWorkConfig;

#[test]
fn local_work_config_new_with_dir() {
    // Java `builder().workDir("/workspace").build()`。
    let config = LocalWorkConfig::new(Some("/workspace"));
    assert_eq!(config.work_dir, Some("/workspace".to_string()));
}

#[test]
fn local_work_config_new_no_dir() {
    let config = LocalWorkConfig::new(None);
    assert!(config.work_dir.is_none());
}

#[test]
fn local_work_config_to_json_carries_work_dir() {
    let config = LocalWorkConfig::new(Some("/tmp"));
    let json = config.to_json();
    assert_eq!(json["work_dir"], "/tmp");
}

#[test]
fn local_work_config_to_json_without_work_dir() {
    let config = LocalWorkConfig::new(None);
    let json = config.to_json();
    assert!(json.get("work_dir").is_none() || json.get("work_dir").unwrap().is_null());
}