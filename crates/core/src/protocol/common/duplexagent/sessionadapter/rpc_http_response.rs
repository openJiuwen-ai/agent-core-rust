use super::{
    rpc_body::RpcBody,
    rpc_frames::RpcFrames,
    rpc_transport::{check_status, header, RpcFailure, RpcKind, RpcRequest, RpcResult},
};
use crate::duplexagent::session::Attributes;

/// 宿主 HTTP 回调返回的原始状态、首部和字节正文。
#[derive(Default)]
pub struct RpcHttpResponse {
    pub status: u16,
    pub headers: Attributes,
    pub body: Vec<u8>,
}

impl RpcHttpResponse {
    pub(super) fn dispatch(
        self,
        request: &RpcRequest,
        frames: &mut RpcFrames<'_>,
    ) -> RpcResult<Option<String>> {
        frames.sent();
        if request.kind == RpcKind::Get && matches!(self.status, 404 | 405) {
            return Ok(None);
        }
        check_status(self.status)?;
        if request.kind == RpcKind::Get {
            if self.body.len() > 16_384 {
                return Err(RpcFailure::invalid("oversized GET response"));
            }
            let item = serde_json::from_slice(&self.body)
                .map_err(|_| RpcFailure::invalid("invalid version response"))?;
            frames.accept(item)?;
        } else if !matches!(self.status, 202 | 204) {
            RpcBody::decode(&self.body, frames)?;
        }
        Ok(request
            .response_header
            .as_deref()
            .and_then(|name| header(&self.headers, name))
            .map(str::to_owned))
    }
}
