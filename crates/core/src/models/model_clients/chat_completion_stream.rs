//! 将 HTTP 响应流交给共用 SSE 解析器。返回流拥有连接，丢弃时一并释放，读取失败不重发请求。
use super::{
    chat_completions_sse_iterator::ChatCompletionsSseIterator,
    engine_streaming_chunk_iterator::LineBuffer,
};
use crate::common::exception::BaseError;
use crate::models::chunk::AssistantMessageChunk;
use futures::stream::BoxStream;
use std::future::Future;

pub(super) fn chat_completion_stream(
    open: impl Future<Output = Result<reqwest::Response, BaseError>> + Send + 'static,
    resolved_model: String,
    read_error: impl Fn(reqwest::Error) -> BaseError + Send + 'static,
) -> BoxStream<'static, Result<AssistantMessageChunk, BaseError>> {
    let stream = async_stream::try_stream! {
        let response=open.await?;
        use futures::StreamExt;
        let mut buffer = LineBuffer::default();
        let mut byte_stream = Box::pin(response.bytes_stream());
        // 传输分块可能落在 UTF-8 字符或 CRLF 中间，遇到完整行再解码。
        while let Some(chunk)=byte_stream.next().await {
            let bytes=chunk.map_err(&read_error)?;
            let lines=buffer.on_raw_chunk(&bytes);
            if !lines.is_empty(){yield lines;}
        }
        let tail=buffer.take_lines(true);
        if !tail.is_empty(){yield tail;}
    };
    ChatCompletionsSseIterator::new(Box::pin(stream), resolved_model).into_stream()
}
