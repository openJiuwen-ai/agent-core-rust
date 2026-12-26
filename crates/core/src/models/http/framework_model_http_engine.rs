use super::{
    model_http_engine::{EngineStream, ModelHttpEngine},
    model_http_execute::ModelHttpExecute,
    model_http_request::ModelHttpRequest,
    model_http_response::ModelHttpResponse,
    model_http_stream::ModelHttpStream,
    model_http_stream_exception::ModelHttpStreamException as Error,
};
use futures::StreamExt;
use serde_json::{json, Value};
use std::time::Duration;

/// 宿主提供两个回调，框架负责请求转换和流式取消。
pub struct FrameworkModelHttpEngine {
    execute_fn: ModelHttpExecute,
    stream_fn: ModelHttpStream,
}

impl FrameworkModelHttpEngine {
    /// 保存可并发调用的非流式和流式传输。
    pub fn new(execute_fn: ModelHttpExecute, stream_fn: ModelHttpStream) -> Self {
        Self {
            execute_fn,
            stream_fn,
        }
    }
}

fn request_view(r: ModelHttpRequest) -> Value {
    json!({
        "method":r.method, "url":r.url, "headers":r.headers, "body":r.body,
        "contentType":r.content_type, "timeout":r.timeout.map(|t|t.as_millis()),
        "insecureTls":r.insecure_tls
    })
}

fn response_of(v: Value) -> ModelHttpResponse {
    ModelHttpResponse {
        status: v["status"]
            .as_u64()
            .and_then(|v| v.try_into().ok())
            .unwrap_or_default(),
        headers: serde_json::from_value(v["headers"].clone()).unwrap_or_default(),
        body: v["body"].as_str().map(str::to_owned),
    }
}

#[async_trait::async_trait]
impl ModelHttpEngine for FrameworkModelHttpEngine {
    async fn execute(&self, request: ModelHttpRequest) -> Result<ModelHttpResponse, Error> {
        (self.execute_fn)(request_view(request))
            .await
            .map(response_of)
    }

    fn execute_stream(&self, request: ModelHttpRequest, idle: Duration) -> EngineStream {
        let (mut stream, mut cancel) = (self.stream_fn)(request_view(request), idle);
        Box::pin(async_stream::stream! {
            while let Some(item) = stream.next().await {
                if item.is_err() {
                    cancel.cancel();
                    yield item;
                    return;
                }
                yield item;
            }
            cancel.complete();
        })
    }
}
