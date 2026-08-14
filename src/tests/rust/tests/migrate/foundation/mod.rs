//! `foundation` 模块测试（迁移自
//! `openjiuwen_src/src/test/java/com/openjiuwen/core/foundation`）。
//!
//! 子模块按被测的 Rust 模块组织，与 Java 命名空间简化对应：
//! - [`llm`]：对应 `llm.output_parsers.JsonOutputParserTest`、
//!   `llm.schema.MergeUtilsTest`、`llm.ModelClientConfigTest`
//!   （Rust 侧位于 `openjiuwen_core::foundation::llm`）。
//! - [`prompt`]：对应 `prompt.PromptAssembleTest`
//!   （Rust 侧位于 `openjiuwen_core::foundation::prompt`）。
//! - [`tool`]：对应 `tool.ToolCardTest`、`tool.function.LocalFunctionTest`、
//!   `tool.mcp.McpToolTest`、`tool.service_api.ApiParamMapperTest`、
//!   `tool.service_api.RestfulApiTest`、`tool.service_api.parser.ResponseParserTest`
//!   （Rust 侧位于 `openjiuwen_core::foundation::tool`）。
//!
//! 每个子模块的 `mod.rs`（本文件整体）提供迁移说明；具体跳过项及原因见各子文件
//! 顶部的模块级注释。

pub mod llm;
pub mod prompt;
pub mod tool;