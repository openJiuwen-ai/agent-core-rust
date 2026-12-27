use super::{model_http_cancellation::ModelHttpCancellation, model_http_engine::EngineStream};
use serde_json::Value;
use std::time::Duration;

/// 宿主的流式请求回调。返回原始字节流及其取消句柄，空闲时间从上一个完整事件开始计算。
pub type ModelHttpStream =
    Box<dyn Fn(Value, Duration) -> (EngineStream, ModelHttpCancellation) + Send + Sync>;
