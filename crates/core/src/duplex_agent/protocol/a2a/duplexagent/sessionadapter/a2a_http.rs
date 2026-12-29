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
    /// 规范化服务地址。已以 /jsonrpc 结尾的地址保留原路径。
    ///
    /// # Errors
    /// 拒绝含凭证、查询、片段或非 HTTP(S) 的地址。
    pub fn rpc(value: &str) -> RpcResult<Url> {
        let base = value.trim_end_matches('/');
        let mut url = Url::parse(base)
            .map_err(|_| RpcFailure::invalid_input("invalid A2A service address"))?;
        validate_endpoint(&url, false)?;
        if !url.path().ends_with("/jsonrpc") {
            url.set_path(&format!("{}/a2a/jsonrpc", url.path().trim_end_matches('/')));
        }
        Ok(url)
    }
    /// 在保持首次出现顺序的同时去重。HTTPS 服务的候选实例也必须使用 HTTPS。
    ///
    /// # Errors
    /// 一项无效就拒绝整个列表，不保留部分候选。
    pub fn instances(addresses: &[String], service: Option<&Url>) -> RpcResult<Vec<Url>> {
        let secure = service.is_some_and(|v| v.scheme() == "https");
        let mut seen = HashSet::new();
        let mut instances = Vec::new();
        for value in addresses {
            let url = Self::rpc(value)?;
            validate_endpoint(&url, secure)?;
            if seen.insert(url.clone()) {
                instances.push(url);
            }
        }
        Ok(instances)
    }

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

pub(super) fn validate_endpoint(address: &Url, secure: bool) -> RpcResult<()> {
    if !address.has_host()
        || !address.username().is_empty()
        || address.password().is_some()
        || address.query().is_some()
        || address.fragment().is_some()
        || !(address.scheme() == "https" || !secure && address.scheme() == "http")
    {
        return Err(RpcFailure::invalid_input("invalid A2A instance address"));
    }
    Ok(())
}
