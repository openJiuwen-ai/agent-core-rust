# Spec: mirror-class-api-alignment

## Purpose

Govern the alignment direction between the rust jar's mirrored core classes (under `crates/openjiuwen-jni/java/`) and the `openjiuwen_src` contract source. `openjiuwen_src` is the authoritative API reference; mirror classes SHALL be corrected to match it, never the reverse.

## Requirements

### Requirement: Mirrored core classes SHALL match the openjiuwen_src contract

When a migrated extension class references a mirrored core class whose signature has drifted from `openjiuwen_src` (the API contract source), the mirrored class in `crates/openjiuwen-jni/java/` SHALL be corrected to align with the src contract. `openjiuwen_src` SHALL NOT be modified.

#### Scenario: tool_calls signature drift is fixed in the mirror

- **WHEN** a migrated extension class references `JniModelContext.getContextWindow` and the `tool_calls` field is dropped relative to the src contract
- **THEN** the mirrored class in `crates/openjiuwen-jni/java/` SHALL be corrected so `tool_calls` is preserved, matching the src contract, and `openjiuwen_src` SHALL remain unchanged

#### Scenario: src is never edited to fix mirror drift

- **WHEN** any mirror-class API drift is discovered during migration
- **THEN** the fix SHALL be applied only under `crates/openjiuwen-jni/java/` (or the Rust side that feeds the mirror), and the `openjiuwen_src` tree SHALL have zero file modifications attributable to this change

### Requirement: Alignment direction SHALL be mirror-to-src, not src-to-mirror

When a signature mismatch is found between a mirrored class and the corresponding `openjiuwen_src` class, the mirrored class SHALL be changed to match the src signature, and the src class SHALL NOT be modified. This fixes the alignment direction as mirror-to-src so `openjiuwen_src` remains the authoritative API reference the rust jar mirrors.

#### Scenario: Drift resolved toward src

- **WHEN** a signature mismatch is found between a mirrored class and the corresponding `openjiuwen_src` class
- **THEN** the mirrored class SHALL be changed to match the src signature, and the src class SHALL NOT be changed to match the mirror

> **2026-09-07 修订注**：core-rust-sink（已归档）内含同 capability 的 delta 更新版
> （26 行差异：细化 mirror-to-src 场景），主 spec 保留早期版语义；差异见 archive 中
> `changes/archive/2026-09-07-core-rust-sink/specs/mirror-class-api-alignment/spec.md`。
