//! 语音端口与协议数据。宿主从此门面接入音频、识别、工具推理和播报。
mod parser;
pub(crate) mod registry;
mod types;

pub use parser::{
    contains_compact_tool_call, parse_fc_output, parse_fc_output_with_config,
    CompactToolCallConfig, CompactToolCallParser, ParsedFcOutput,
};
pub use types::*;
