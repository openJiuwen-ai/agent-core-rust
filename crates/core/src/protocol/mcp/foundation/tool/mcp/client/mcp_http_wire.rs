//! 宿主和内建客户端共用的 MCP HTTP 传输契约。释放响应流即取消剩余读取。
use futures::{stream::BoxStream, StreamExt};
use std::time::Duration;

/// 一次 MCP HTTP 交换的响应。宿主按到达顺序返回原始字节，允许跨块的 UTF-8 及 SSE 帧。
pub struct McpHttpResponse {
    /// HTTP 状态码，即使不是 2xx 也应按原样返回。
    pub status: reqwest::StatusCode,
    /// 响应头，需保留 Content-Type 和 Mcp-Session-Id。
    pub headers: reqwest::header::HeaderMap,
    /// 响应体字节流。错误信息中不得包含认证头和 URL 查询参数。
    pub body: BoxStream<'static, Result<Vec<u8>, String>>,
}

/// 可在多个 MCP 请求间复用的 HTTP 收发实现。调用方负责响应帧解码及关联。
#[async_trait::async_trait]
pub trait McpHttpWire: Send + Sync {
    /// 发送单个请求并在收到响应头时返回。不得自动重放请求或跨域转发认证信息。
    /// 丢弃该 future 或响应体时，应终止对应的网络操作。
    ///
    /// # Errors
    /// 收到响应头之前的传输错误返回不含凭据的错误信息。后续读错误由响应流传递。
    async fn execute(&self, request: reqwest::Request) -> Result<McpHttpResponse, String>;
}

impl McpHttpResponse {
    pub(crate) async fn chunk(&mut self) -> Result<Option<Vec<u8>>, String> {
        self.body.next().await.transpose()
    }

    /// 匹配到当前请求的回复即可结束读取，无需等待长连接关闭。
    pub(super) async fn execute_until(
        mut self,
        timeout: Duration,
        mut on_chunk: impl FnMut(&[u8]) -> Result<bool, String>,
    ) -> Result<bool, StreamException> {
        let status = i32::from(self.status.as_u16());
        loop {
            let next = tokio::time::timeout(timeout, self.chunk())
                .await
                .map_err(|error| {
                    StreamException::new("MCP stream idle timeout".into(), status).with_cause(error)
                })?
                .map_err(|message| {
                    StreamException::new(message.clone(), status)
                        .with_cause(std::io::Error::other(message))
                })?;
            let Some(bytes) = next else { return Ok(false) };
            if on_chunk(&bytes).map_err(|message| StreamException::new(message, status))? {
                return Ok(true);
            }
        }
    }
}

/// 保留底层原因和 HTTP 状态的传输错误。
#[derive(Debug)]
pub struct StreamException {
    message: String,
    status: i32,
    cause: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl StreamException {
    /// 构造未附加底层异常的传输错误。
    pub fn new(message: String, status: i32) -> Self {
        Self {
            message,
            status,
            cause: None,
        }
    }

    /// 附加原始错误并保留传输层描述。
    pub fn with_cause(mut self, cause: impl std::error::Error + Send + Sync + 'static) -> Self {
        self.cause = Some(Box::new(cause));
        self
    }

    /// 无响应时返回调用方提供的状态码，不将有符号错误码截断。
    pub fn status(&self) -> i32 {
        self.status
    }

    pub(super) fn check_response(status: u16) -> Result<(), Self> {
        if (200..300).contains(&status) {
            return Ok(());
        }
        let message = match status {
            400 | 404 => "MCP session not found".to_owned(),
            _ => format!("MCP POST failed. Status code: {status}"),
        };
        Err(Self::new(message, i32::from(status)))
    }
}

impl std::fmt::Display for StreamException {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for StreamException {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause
            .as_deref()
            .map(|e| e as &(dyn std::error::Error + 'static))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_chunk_boundary_preserves_utf8_and_final_event() {
        let input = ": ping\r\n\r\ndata: 中文\r\ndata: 2\r\n\r\ndata: next\n\ndata: final";
        for at in 0..=input.len() {
            let mut decoder = crate::common::sse_decoder::SseDecoder::default();
            let mut out = decoder.append(&input.as_bytes()[..at]).unwrap();
            out.extend(decoder.append(&input.as_bytes()[at..]).unwrap());
            out.extend(decoder.finish().unwrap());
            assert_eq!(out, ["中文\n2", "next", "final"]);
            assert_eq!(decoder.pending(), 0);
        }
    }
}

#[test]
fn stream_failures_preserve_session_status_and_original_error() {
    use std::error::Error;
    for status in [200, 202, 204, 299] {
        StreamException::check_response(status).unwrap();
    }
    for status in [400, 404, 503] {
        let failure = StreamException::check_response(status).unwrap_err();
        assert_eq!(failure.status(), i32::from(status));
        assert!(failure.source().is_none());
        assert_eq!(
            failure.to_string(),
            if status == 503 {
                "MCP POST failed. Status code: 503"
            } else {
                "MCP session not found"
            }
        );
    }
    let failure = StreamException::new("read".to_owned(), -1)
        .with_cause(std::io::Error::from(std::io::ErrorKind::TimedOut));
    assert_eq!(failure.status(), -1);
    assert!(failure.source().unwrap().is::<std::io::Error>());
}
