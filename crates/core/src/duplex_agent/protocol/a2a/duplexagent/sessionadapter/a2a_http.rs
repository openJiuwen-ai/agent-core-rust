use super::*;
use futures::future::BoxFuture;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// 绑定宿主的 HTTP 实现。流回调逐帧推送完整的 JSON-RPC 信封或 SSE 事件。
pub struct A2aHttp {
    execute:
        Box<dyn Fn(A2aHttpRequest) -> BoxFuture<'static, RpcResult<RpcHttpResponse>> + Send + Sync>,
    open: Box<dyn Fn(A2aHttpRequest, RpcCallbacks) -> RpcResult<RpcCancel> + Send + Sync>,
}
impl A2aHttp {
    /// 对流式委派使用 open，其余方法使用 execute。回调返回错误时不切换后端。
    pub fn bind(
        execute: impl Fn(A2aHttpRequest) -> BoxFuture<'static, RpcResult<RpcHttpResponse>>
            + Send
            + Sync
            + 'static,
        open: impl Fn(A2aHttpRequest, RpcCallbacks) -> RpcResult<RpcCancel> + Send + Sync + 'static,
    ) -> Arc<dyn RpcTransport> {
        Arc::new(Self {
            execute: Box::new(execute),
            open: Box::new(open),
        })
    }
    /// 并发组清理时，若宿主仍持有连接，按 100、200 和 400 毫秒退避重试。
    pub fn release_when_idle(
        release: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> impl Fn(&str) + Send + Sync {
        let release = Arc::new(release);
        move |group| {
            if !matches!(catch_unwind(AssertUnwindSafe(|| release(group))), Ok(false)) {
                return;
            }
            let Ok(runtime) = tokio::runtime::Handle::try_current() else {
                return;
            };
            let release = release.clone();
            let group = group.to_string();
            runtime.spawn(async move {
                for delay in [100, 200, 400] {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    if !matches!(
                        catch_unwind(AssertUnwindSafe(|| release(&group))),
                        Ok(false)
                    ) {
                        return;
                    }
                }
            });
        }
    }
}
#[async_trait]
impl RpcTransport for A2aHttp {
    async fn exchange(
        &self,
        request: RpcRequest,
        frames: &mut RpcFrames<'_>,
    ) -> RpcResult<Option<String>> {
        let wire = A2aHttpRequest::from_rpc(&request)?;
        if request.method == "SendStreamingMessage" {
            super::super::rpc_response_stream::consume(request.remaining, frames, true, |cb| {
                (self.open)(wire, cb)
            })
            .await?;
        } else {
            let response = tokio::time::timeout(request.remaining, (self.execute)(wire))
                .await
                .map_err(|_| RpcFailure::timeout(SendEvidence::Unknown))??;
            response.dispatch(&request, frames)?;
        }
        Ok(None)
    }
}
