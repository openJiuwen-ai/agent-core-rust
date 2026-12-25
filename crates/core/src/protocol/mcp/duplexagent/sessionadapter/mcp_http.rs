use super::*;
use futures::future::BoxFuture;

/// 将宿主 HTTP 处理器绑定到 MCP，工具调用读取原始分块，协商和目录请求读取完整响应。
pub struct McpHttp {
    execute:
        Box<dyn Fn(RpcRequest) -> BoxFuture<'static, RpcResult<RpcHttpResponse>> + Send + Sync>,
    open: Box<dyn Fn(RpcRequest, RpcCallbacks) -> RpcResult<RpcCancel> + Send + Sync>,
}
impl McpHttp {
    /// 注册两个请求回调。回调失败时不会隐式尝试其他传输。
    pub fn bind(
        execute: impl Fn(RpcRequest) -> BoxFuture<'static, RpcResult<RpcHttpResponse>>
            + Send
            + Sync
            + 'static,
        open: impl Fn(RpcRequest, RpcCallbacks) -> RpcResult<RpcCancel> + Send + Sync + 'static,
    ) -> Arc<dyn RpcTransport> {
        Arc::new(Self {
            execute: Box::new(execute),
            open: Box::new(open),
        })
    }
}
#[async_trait]
impl RpcTransport for McpHttp {
    async fn exchange(
        &self,
        mut request: RpcRequest,
        frames: &mut RpcFrames<'_>,
    ) -> RpcResult<Option<String>> {
        request.headers = request.http_headers();
        if request.method == "tools/call" {
            super::super::rpc_response_stream::consume(request.remaining, frames, false, |cb| {
                (self.open)(request, cb)
            })
            .await?;
            return Ok(None);
        }
        let response = tokio::time::timeout(request.remaining, (self.execute)(request.clone()))
            .await
            .map_err(|_| RpcFailure::timeout(SendEvidence::Unknown))??;
        response.dispatch(&request, frames)
    }
}
