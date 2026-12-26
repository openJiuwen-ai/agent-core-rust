use super::*;

/// 给宿主 HTTP 实现的完整请求。group 用于保留同一批重叠任务的连接归属。
pub struct A2aHttpRequest {
    pub url: Url,
    pub headers: Attributes,
    pub body: String,
    pub timeout: Duration,
    pub group: Option<String>,
}
impl A2aHttpRequest {
    pub(super) fn from_rpc(req: &RpcRequest) -> RpcResult<Self> {
        let headers = req.http_headers();
        let group = header(&headers, AFFINITY).map(str::to_owned);
        let body = req
            .body()
            .ok_or_else(|| RpcFailure::invalid_input("A2A requires JSON-RPC POST"))?;
        Ok(Self {
            url: req.address.clone(),
            headers,
            body,
            timeout: req.remaining,
            group,
        })
    }
}
