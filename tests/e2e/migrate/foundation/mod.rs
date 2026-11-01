//! `foundation` 模块测试（迁移自
//! `openjiuwen_src/src/test/java/com/openjiuwen/core/foundation`）。
//!
//! 子模块按被测的 Rust 模块组织，与 Java 命名空间简化对应：
//! - [`llm`]：对应 `llm.output_parsers.JsonOutputParserTest`、
//!   `llm.schema.MergeUtilsTest`、`llm.ModelClientConfigTest`
//!   （公开路径 `openjiuwen_core::models`，实现位于 crate 私有的 `foundation::llm`）。
//! - [`prompt`]：对应 `prompt.PromptAssembleTest`
//!   （公开路径 `openjiuwen_core::models`，实现位于 crate 私有的 `foundation::prompt`）。
//! - [`tool`]：对应 `tool.ToolCardTest`、`tool.function.LocalFunctionTest`、
//!   `tool.mcp.McpToolTest`
//!   （公开路径 `openjiuwen_core::tools`，实现位于 crate 私有的 `foundation::tool`；
//!   原 `ApiParamMapperTest` / `RestfulApiTest` / `ResponseParserTest`（service_api 子树）
//!   已随 service_api 收缩为 crate 私有而移除，见 `tool.rs` 头注）。
//!
//! 每个子模块的 `mod.rs`（本文件整体）提供迁移说明；具体跳过项及原因见各子文件
//! 顶部的模块级注释。

pub mod llm;
pub mod prompt;
pub mod tool;