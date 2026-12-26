use crate::{
    common::exception::BaseError,
    models::{generation::VideoGenerationResponse, UserMessage},
};
use serde_json::{Map, Value};

/// 视频生成回调。宿主应保留附加参数并将执行错误传给调用方。
pub type ModelVideoGeneration = Box<
    dyn Fn(
            &[UserMessage],
            &str,
            &str,
            &str,
            &str,
            &str,
            i32,
            bool,
            bool,
            &str,
            Option<i32>,
            &Map<String, Value>,
        ) -> Result<VideoGenerationResponse, BaseError>
        + Send
        + Sync,
>;
