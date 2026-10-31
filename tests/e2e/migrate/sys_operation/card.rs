//! 迁移自 Java `SysOperationCardTest.java`（card 创建 + work_config 部分）与
//! `OperationModeTest.java`（枚举相等性 + serde 部分）。
//!
//! Java 的 `SysOperationCard` 有 `generateToolId` / `validateMode` / `fs()` /
//! `shell()` / `code()`（返回 `ToolIdProxy`）/ builder 等；Rust 的
//! `SysOperationCard::new(mode, work_config)` 只保留 id（自动生成）+ mode +
//! work_config，且 `OperationMode` 是无值枚举（无 `getValue` / `fromString`）。
//! 因此仅迁移与 card/mode 自身状态相关的语义，其余跳过（详见 `mod.rs`）。

// —— 2026-10-11（C02 门面收窄）：子模块转 `pub(crate)`，四个类型改为根平铺路径 ——
use openjiuwen_core::sys_operation::{LocalWorkConfig, OperationMode, SysOperationCard};

// ==================== SysOperationCard ====================

#[test]
fn sys_operation_card_new_sets_mode_and_work_config() {
    // Java `testBuilderFields`（Rust 无 builder，用 `new` 等价）。
    let card = SysOperationCard::new(
        OperationMode::Local,
        serde_json::json!({"work_dir": "/tmp"}),
    );
    assert_eq!(card.mode, OperationMode::Local);
    assert_eq!(card.work_config["work_dir"], "/tmp");
    // id 由 `new` 自动生成，非空。
    assert!(!card.id.is_empty());
}

#[test]
fn sys_operation_card_new_sandbox_mode() {
    let card = SysOperationCard::new(OperationMode::Sandbox, serde_json::json!({}));
    assert_eq!(card.mode, OperationMode::Sandbox);
    assert!(card.work_config.is_object());
}

#[test]
fn sys_operation_card_serde_roundtrip() {
    // Java `DataClassCoverage` 风格的 equals/hashCode 语义由 serde 往返覆盖。
    let card = SysOperationCard::new(
        OperationMode::Local,
        serde_json::json!({"work_dir": "/workspace"}),
    );
    let json = serde_json::to_string(&card).unwrap();
    let back: SysOperationCard = serde_json::from_str(&json).unwrap();
    assert_eq!(back.id, card.id);
    assert_eq!(back.mode, card.mode);
    assert_eq!(back.work_config, card.work_config);
}

#[test]
fn sys_operation_card_work_config_from_local_work_config() {
    // Java `testBuilderFields` 中 `workConfig` 由 `LocalWorkConfig` 构建后塞入
    // card；Rust 侧用 `LocalWorkConfig::to_json()` 得到一样的 work_config。
    let work_config = LocalWorkConfig::new(Some("/tmp")).to_json();
    let card = SysOperationCard::new(OperationMode::Local, work_config);
    assert_eq!(card.work_config["work_dir"], "/tmp");
}

// ==================== OperationMode ====================

#[test]
fn operation_mode_values_equal() {
    // Java `OperationMode.LOCAL.getValue()` == "local" / SANDBOX == "sandbox"
    // 在 Rust 无 getValue；此处按枚举相等性表达等价语义。
    assert_eq!(OperationMode::Local, OperationMode::Local);
    assert_eq!(OperationMode::Sandbox, OperationMode::Sandbox);
    assert_ne!(OperationMode::Local, OperationMode::Sandbox);
}

#[test]
fn operation_mode_serde_roundtrip() {
    // Java `fromString("local")` / `fromString("sandbox")` 的等价物：serde
    // 反序列化变体名。
    let l: OperationMode = serde_json::from_str(r#""Local""#).unwrap();
    assert_eq!(l, OperationMode::Local);
    let s: OperationMode = serde_json::from_str(r#""Sandbox""#).unwrap();
    assert_eq!(s, OperationMode::Sandbox);
}

// ==========================================================================
// 集成测试（原 src/tests/migrate/it，已按模块并入本文件）
// ==========================================================================
// Java `systemtest/SysOpSystemTest.java`：testSysOperationCreation /
// testSysOperationCardConfig（card/mode/config 集成视角）。Rust 用
// `SysOperationCard::new(mode, work_config)` 表达；id 为自动生成（Java 显式
// 设 id，Rust 断言非空）。

#[test]
fn sys_operation_creation_in_local_mode() {
    // Java testSysOperationCreation
    let card = SysOperationCard::new(OperationMode::Local, serde_json::json!({}));
    assert_eq!(card.mode, OperationMode::Local);
    assert!(!card.id.is_empty());
}

#[test]
fn sys_operation_card_with_local_work_config() {
    // Java testSysOperationCardConfig
    let work_config = LocalWorkConfig::new(Some("/tmp")).to_json();
    let card = SysOperationCard::new(OperationMode::Local, work_config);
    assert!(!card.id.is_empty());
    assert_eq!(card.mode, OperationMode::Local);
    assert_eq!(card.work_config["work_dir"], "/tmp");
}

#[test]
fn sys_operation_sandbox_mode_card() {
    // Java testSysOperationCreation 的 SANDBOX 变体
    let card = SysOperationCard::new(OperationMode::Sandbox, serde_json::json!({}));
    assert_eq!(card.mode, OperationMode::Sandbox);
    assert_ne!(OperationMode::Local, OperationMode::Sandbox);
}

#[test]
fn sys_operation_card_serde_roundtrip_integration() {
    // 与上方 `sys_operation_card_serde_roundtrip` 同源（Java DataClass 风格
    // equals/hashCode）；此处保留系统级视角的 serde 往返断言。
    let card = SysOperationCard::new(OperationMode::Local, serde_json::json!({"work_dir": "/workspace"}));
    let json_text = serde_json::to_string(&card).unwrap();
    let back: SysOperationCard = serde_json::from_str(&json_text).unwrap();
    assert_eq!(back.id, card.id);
    assert_eq!(back.mode, card.mode);
    assert_eq!(back.work_config, card.work_config);
}