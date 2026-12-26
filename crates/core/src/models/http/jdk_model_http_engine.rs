use super::{
    model_http_engine::{EngineStream, ModelHttpEngine},
    model_http_request::ModelHttpRequest,
    model_http_response::ModelHttpResponse,
    model_http_stream_exception::ModelHttpStreamException as Error,
};
use std::time::Duration;
/// 使用原生客户端实现 Java 默认传输。TLS 策略在创建时固定。
pub(crate) struct JdkModelHttpEngine(pub(crate) reqwest::Client);
impl JdkModelHttpEngine {
    fn to_http_request(&self, r: ModelHttpRequest) -> Result<reqwest::RequestBuilder, Error> {
        let method = r
            .method
            .parse()
            .map_err(|_| Error::new("invalid HTTP method", 0))?;
        let mut builder = self.0.request(method, r.url);
        if !r
            .headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("content-type"))
        {
            if let Some(content) = r.content_type {
                builder = builder.header("Content-Type", content)
            }
        }
        for (k, v) in r.headers {
            builder = builder.header(k, v)
        }
        if let Some(body) = r.body {
            builder = builder.body(body)
        }
        if let Some(timeout) = r.timeout {
            builder = builder.timeout(timeout)
        }
        Ok(builder)
    }
}
#[async_trait::async_trait]
impl ModelHttpEngine for JdkModelHttpEngine {
    async fn execute(&self, r: ModelHttpRequest) -> Result<ModelHttpResponse, Error> {
        let response = self.to_http_request(r)?.send().await?;
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .filter_map(|(k, v)| Some((k.to_string(), v.to_str().ok()?.to_string())))
            .collect();
        Ok(ModelHttpResponse {
            status,
            headers,
            body: Some(response.text().await?),
        })
    }
    fn execute_stream(&self, r: ModelHttpRequest, idle: Duration) -> EngineStream {
        let request = self.to_http_request(r);
        Box::pin(async_stream::try_stream! {
            let mut response = request?.send().await?.error_for_status()?;
            while let Some(chunk) = tokio::time::timeout(idle, response.chunk()).await
                .map_err(|_| Error::new("model stream idle timeout", 0))?? {
                yield chunk.to_vec();
            }
        })
    }
}
