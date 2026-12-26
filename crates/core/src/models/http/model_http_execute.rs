use super::model_http_stream_exception::ModelHttpStreamException;
use futures::future::BoxFuture;
use serde_json::Value;

/// 宿主的一次性请求回调。输入包含请求头和正文，输出包含 status、headers 和 body。
pub type ModelHttpExecute =
    Box<dyn Fn(Value) -> BoxFuture<'static, Result<Value, ModelHttpStreamException>> + Send + Sync>;
