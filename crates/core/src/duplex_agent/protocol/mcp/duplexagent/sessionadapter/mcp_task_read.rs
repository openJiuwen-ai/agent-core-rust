use super::*;

/// 所有任务查询沿用最初的地址、凭证和会话标识。通知不充当 RPC 答复。
pub(super) struct McpTaskRead<'a> {
    pub attempt: &'a Arc<ProtocolAttempt>,
    pub address: &'a Url,
    pub headers: &'a Attributes,
}
impl McpTaskRead<'_> {
    pub(super) async fn fetch(&self, method: &str, params: Value) -> RpcResult<Value> {
        let request = request(
            self.address,
            self.headers,
            method,
            params,
            self.attempt.remaining()?,
        );
        let mut response = None;
        self.attempt
            .rpc(request, method == "tools/call", |frame| {
                if frame.get("method").is_some() {
                    self.attempt.report(ReportKind::Control, frame, None, false);
                    return Ok(false);
                }
                response = Some(frame);
                Ok(true)
            })
            .await?;
        response.ok_or_else(|| RpcFailure::invalid("missing MCP response"))
    }
}
