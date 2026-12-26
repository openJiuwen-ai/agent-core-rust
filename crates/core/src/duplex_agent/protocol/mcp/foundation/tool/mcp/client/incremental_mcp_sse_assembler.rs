//! 每个 MCP 流持有独立的事件缓冲，和会话协议共享 SSE 分帧规则。
use crate::common::sse_decoder::SseDecoder;
#[derive(Default)]
pub(super) struct IncrementalMcpSseAssembler(SseDecoder);

impl IncrementalMcpSseAssembler {
    pub(super) fn pending(&self) -> usize {
        self.0.pending()
    }

    /// 追加传输块，保留未闭合的事件。
    pub(super) fn append(&mut self, chunk: &[u8]) -> Result<Vec<String>, std::str::Utf8Error> {
        self.0.append(chunk)
    }

    /// 释放连接前处理最后一个事件。
    pub(super) fn finish(&mut self) -> Result<Vec<String>, std::str::Utf8Error> {
        self.0.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn byte_boundaries() {
        let mut a = IncrementalMcpSseAssembler::default();
        let mut out = vec![];
        for b in "data: 早\r\ndata: 安\r\n\r\ndata: 好".as_bytes() {
            out.extend(a.append(&[*b]).unwrap())
        }
        out.extend(a.finish().unwrap());
        assert_eq!(out, ["早\n安", "好"]);
        assert!(a.finish().unwrap().is_empty());
    }
}
