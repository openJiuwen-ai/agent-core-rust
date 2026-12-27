use super::{
    rpc_frames::RpcFrames,
    rpc_transport::{RpcFailure, RpcResult},
};
use crate::common::sse_decoder::SseDecoder;

/// 未消费响应的最大字节数，约束单条 JSON 及连续 SSE 的未完成部分。
pub(super) const MAX_PENDING: usize = 4 * 1024 * 1024;

#[derive(Default)]
pub(super) struct RpcBody {
    json: Vec<u8>,
    events: Option<SseDecoder>,
}

impl RpcBody {
    pub(super) fn append(&mut self, mut bytes: &[u8], frames: &mut RpcFrames<'_>) -> RpcResult<()> {
        let pending = self
            .events
            .as_ref()
            .map_or(self.json.len(), SseDecoder::pending);
        if bytes.len() > MAX_PENDING.saturating_sub(pending) {
            return Err(RpcFailure::invalid("oversized HTTP response"));
        }
        if self.events.is_none() && self.json.is_empty() {
            bytes = bytes.trim_ascii_start();
            let Some(first) = bytes.first() else {
                return Ok(());
            };
            if *first != b'{' {
                self.events = Some(SseDecoder::default());
            }
        }
        if let Some(events) = self.events.as_mut() {
            for event in events
                .append(bytes)
                .map_err(|_| RpcFailure::invalid("invalid UTF-8"))?
            {
                if frames.complete() {
                    break;
                }
                super::rpc_transport::decode_frame(event.as_bytes(), frames)?;
            }
        } else {
            self.json.extend_from_slice(bytes);
        }
        Ok(())
    }

    pub(super) fn finish(&mut self, frames: &mut RpcFrames<'_>) -> RpcResult<()> {
        if frames.complete() {
            return Ok(());
        }
        if let Some(events) = self.events.as_mut() {
            for event in events
                .finish()
                .map_err(|_| RpcFailure::invalid("invalid UTF-8"))?
            {
                super::rpc_transport::decode_frame(event.as_bytes(), frames)?;
            }
        } else {
            super::rpc_transport::decode_frame(&self.json, frames)?;
        }
        Ok(())
    }

    pub(super) fn decode(data: &[u8], frames: &mut RpcFrames<'_>) -> RpcResult<()> {
        let mut body = Self::default();
        body.append(data, frames)?;
        body.finish(frames)
    }
}
