use crate::{
    common::exception::BaseError,
    models::{generation::AudioGenerationResponse, UserMessage},
};
use serde_json::{Map, Value};

/// 语音生成回调。宿主应保留附加参数并将执行错误传给调用方。
pub type ModelSpeechGeneration = Box<
    dyn Fn(
            &[UserMessage],
            &str,
            &str,
            &str,
            &Map<String, Value>,
        ) -> Result<AudioGenerationResponse, BaseError>
        + Send
        + Sync,
>;
