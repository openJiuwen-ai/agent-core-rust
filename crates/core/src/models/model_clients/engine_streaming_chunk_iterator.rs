#[derive(Default)]
pub(crate) struct LineBuffer(Vec<u8>);
impl LineBuffer {
    pub(crate) fn extend(&mut self, chunk: &[u8]) {
        self.0.extend_from_slice(chunk);
    }
    pub(crate) fn take_lines(&mut self, eof: bool) -> Vec<String> {
        let n = if eof {
            self.0.len()
        } else {
            self.0
                .iter()
                .rposition(|b| *b == b'\n')
                .map_or(0, |i| i + 1)
        };
        if n == 0 {
            return Vec::new();
        }
        let lines = String::from_utf8_lossy(&self.0[..n])
            .lines()
            .map(str::to_owned)
            .collect();
        self.0.drain(..n);
        lines
    }
}

use super::chat_completions_sse_iterator::ChatCompletionsSseIterator;
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::models::{chunk::AssistantMessageChunk, http::model_http_engine::EngineStream};
use futures::{stream::BoxStream, StreamExt};
use std::time::Duration;

/// 两种 HTTP 路径均忽略 SSE 注释及空行，终止帧交给迭代器关闭连接。
pub(super) fn parse_sse_line(line: &str) -> Option<&str> {
    line.trim()
        .strip_prefix("data:")
        .map(str::trim)
        .filter(|data| !data.is_empty())
}

fn wrap_failure(
    error: crate::models::http::model_http_stream_exception::ModelHttpStreamException,
) -> BaseError {
    build_error(StatusCode::ModelCallFailed, error.to_string())
}

pub(super) fn stream(
    mut input: EngineStream,
    idle: Duration,
    resolved_model: String,
) -> BoxStream<'static, Result<AssistantMessageChunk, BaseError>> {
    let lines = async_stream::try_stream! {
        let mut buffer = LineBuffer::default();
        loop {
            let (lines, done) = buffer.read_next_chunk(&mut input, idle).await?;
            if !lines.is_empty() { yield lines; }
            if done { break; }
        }
    };
    ChatCompletionsSseIterator::new(Box::pin(lines), resolved_model).into_stream()
}

impl LineBuffer {
    pub(super) fn on_raw_chunk(&mut self, bytes: &[u8]) -> Vec<String> {
        self.extend(bytes);
        if Self::index_of_newline(bytes).is_some() {
            self.take_lines(false)
        } else {
            Vec::new()
        }
    }
    fn index_of_newline(bytes: &[u8]) -> Option<usize> {
        bytes.iter().position(|&b| b == b'\n')
    }
    fn drain_line_buffer(&mut self) -> Vec<String> {
        self.take_lines(true)
    }
    async fn read_next_chunk(
        &mut self,
        input: &mut EngineStream,
        idle: Duration,
    ) -> Result<(Vec<String>, bool), BaseError> {
        // 只有完整的 SSE 行才能刷新空闲时钟。
        tokio::time::timeout(idle, async {
            while let Some(bytes) = input.next().await {
                let lines = self.on_raw_chunk(&bytes.map_err(wrap_failure)?);
                if !lines.is_empty() {
                    return Ok((lines, false));
                }
            }
            Ok((self.drain_line_buffer(), true))
        })
        .await
        .map_err(|_| {
            build_error(
                StatusCode::ModelCallFailed,
                "Model HTTP stream idle timeout",
            )
        })?
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn engine_sse_keeps_whitespace_usage_and_finish_only_events() {
        let data = concat!(
            r#"data: {"choices":[{"delta":{}}]}"#,
            "\n",
            r#"data: {"choices":[{"delta":{"content":" "}}],"usage":{"prompt_tokens":4}}"#,
            "\n",
            r#"data: {"choices":[{"finish_reason":"length"}]}"#,
            "\ndata: [DONE]\ndata: {\n"
        );
        let source =
            futures::stream::iter([Ok(data.as_bytes().to_vec())]).chain(futures::stream::pending());
        let mut events = stream(Box::pin(source), Duration::from_secs(1), "model".into());
        let empty = events.next().await.unwrap().unwrap();
        assert_eq!(empty.content.as_deref(), Some(""));
        assert_eq!(empty.usage_metadata.unwrap().model_name, "model");
        let c = events.next().await.unwrap().unwrap();
        assert_eq!(c.content.as_deref(), Some(" "));
        assert_eq!(c.usage_metadata.unwrap().input_tokens, 4);
        assert_eq!(
            events
                .next()
                .await
                .unwrap()
                .unwrap()
                .finish_reason
                .as_deref(),
            Some("length")
        );
        assert!(events.next().await.is_none());
    }

    #[tokio::test]
    async fn idle_engine_and_partial_line_time_out() {
        let stream_in = futures::stream::iter([Ok(b"data: partial".to_vec())])
            .chain(futures::stream::pending());
        let mut out = stream(
            Box::pin(stream_in),
            Duration::from_millis(10),
            "model".into(),
        );
        assert!(out.next().await.unwrap().is_err());
        assert!(out.next().await.is_none());
    }
    #[test]
    fn fragmented_utf8_and_trailing_unterminated_data() {
        let bytes = "data: 你好\r\ndata: [DONE]".as_bytes();
        for at in 0..=bytes.len() {
            let mut buf = LineBuffer::default();
            buf.extend(&bytes[..at]);
            let mut lines = buf.take_lines(false);
            buf.extend(&bytes[at..]);
            lines.extend(buf.take_lines(true));
            assert_eq!(lines, ["data: 你好", "data: [DONE]"]);
            assert!(buf.take_lines(true).is_empty());
        }
    }
}
