use super::{
    model_http_request::ModelHttpRequest, model_http_response::ModelHttpResponse,
    model_http_stream_exception::ModelHttpStreamException,
};
use futures::stream::BoxStream;
/// 原始响应流。任一分片可以只含一个 UTF-8 字符的部分字节。
pub type EngineStream = BoxStream<'static, Result<Vec<u8>, ModelHttpStreamException>>;
/// 可由多个模型请求共享的 HTTP 传输接口。
#[async_trait::async_trait]
pub trait ModelHttpEngine: Send + Sync {
    /// 获取包含状态码、头部和可选正文的响应。
    ///
    /// # Errors
    /// 无法发送请求或读取正文时返回传输错误。
    async fn execute(
        &self,
        request: ModelHttpRequest,
    ) -> Result<ModelHttpResponse, ModelHttpStreamException>;
    /// 读取响应体。消费方丢弃流时应停止底层传输，空闲超时须为正值。
    fn execute_stream(
        &self,
        request: ModelHttpRequest,
        idle_timeout: std::time::Duration,
    ) -> EngineStream;
}
impl std::fmt::Debug for dyn ModelHttpEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ModelHttpEngine")
    }
}
