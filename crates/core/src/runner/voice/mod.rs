//! 语音 turn 的执行器（第 5 层 `runner`）。

mod ability_tool_executor;
#[cfg(feature = "net-http")]
mod http_audio_fc_client;
mod voice_agent_turn_executor;
mod voice_turn_runtime;

pub use ability_tool_executor::AbilityVoiceToolExecutor;
#[cfg(feature = "net-http")]
pub use http_audio_fc_client::{HttpAudioFcClient, HttpAudioFcConfig};
pub use voice_agent_turn_executor::VoiceAgentTurnExecutor;
pub use voice_turn_runtime::{
    NoopVoiceTurnListener, VoiceTurnRuntime, VoiceTurnRuntimeConfig, VoiceTurnRuntimeDeps,
};
