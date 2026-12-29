//! 语音端口与协议数据。宿主从此门面接入音频、识别、工具推理和播报。
mod parser;
pub(crate) mod registry;
mod types;

pub use parser::{
    contains_compact_tool_call, parse_fc_output, parse_fc_output_with_config,
    CompactToolCallConfig, CompactToolCallParser, ParsedFcOutput,
};
pub use types::*;

#[cfg(feature = "net-http")]
mod http_audio_fc_client;
mod voice_agent_turn_executor;
#[path = "../host/voice_turn_runtime.rs"]
mod voice_turn_runtime;

#[cfg(feature = "net-http")]
pub use http_audio_fc_client::{HttpAudioFcClient, HttpAudioFcConfig};
pub use voice_agent_turn_executor::VoiceAgentTurnExecutor;
pub use voice_turn_runtime::{
    NoopVoiceTurnListener, VoiceTurnRuntime, VoiceTurnRuntimeConfig, VoiceTurnRuntimeDeps,
};
