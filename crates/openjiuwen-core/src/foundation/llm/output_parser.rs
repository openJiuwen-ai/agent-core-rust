use crate::common::exception::{build_error, BaseError, StatusCode};
use futures::Stream;
use std::pin::Pin;

/// Trait for parsing LLM output into the desired format.
///
/// Mirrors java `com.openjiuwen.core.foundation.llm.output_parsers.BaseOutputParser`
/// (Python's `BaseOutputParser` ABC). Concrete parsers implement `parse` for
/// batch output and `stream_parse` for streaming fragments.
///
/// Note: the rust `BaseModelClient` trait simplifies the java `invoke`/`stream`
/// signatures (no `outputParser` positional arg - per-call overrides go through
/// `ModelRequestConfig`), so this trait currently has no in-tree consumer. It
/// is provided for API parity with the java sink so downstream consumers
/// (extensions that register an output parser) can adopt it without a
/// java<->rust boundary mismatch - the same "translate to align java
/// capability, java retained" pattern used for `common::reactive`.
pub trait BaseOutputParser: Send + Sync {
    /// Parse LLM output (an assistant message or its content string).
    ///
    /// `inputs` is the raw LLM output as a JSON value (an assistant message
    /// object or a string content). Returns the parsed result. Mirrors java
    /// `parse(Object inputs)`.
    fn parse(&self, inputs: &serde_json::Value) -> Result<serde_json::Value, BaseError>;

    /// Parse streaming LLM output.
    ///
    /// `streaming_inputs` is a stream of `AssistantMessageChunk`-like values
    /// (or string fragments). Returns a stream of parsed fragments. Mirrors
    /// java `streamParse(Iterator<Object>)` returning an iterator.
    fn stream_parse(
        &self,
        streaming_inputs: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>>,
    ) -> Pin<Box<dyn Stream<Item = Result<serde_json::Value, BaseError>> + Send>>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;

    /// Identity parser - returns input unchanged. Reference impl + test mock.
    struct IdentityParser;

    impl BaseOutputParser for IdentityParser {
        fn parse(&self, inputs: &serde_json::Value) -> Result<serde_json::Value, BaseError> {
            Ok(inputs.clone())
        }

        fn stream_parse(
            &self,
            streaming_inputs: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>>,
        ) -> Pin<Box<dyn Stream<Item = Result<serde_json::Value, BaseError>> + Send>> {
            Box::pin(streaming_inputs.map(Ok))
        }
    }

    /// Parser that extracts the `content` string from an assistant-message-like
    /// object (or returns string inputs as-is).
    struct ContentExtractor;

    impl BaseOutputParser for ContentExtractor {
        fn parse(&self, inputs: &serde_json::Value) -> Result<serde_json::Value, BaseError> {
            match inputs {
                serde_json::Value::String(s) => Ok(serde_json::Value::String(s.clone())),
                serde_json::Value::Object(map) => {
                    if let Some(content) = map.get("content") {
                        Ok(content.clone())
                    } else {
                        Err(build_error(
                            StatusCode::ModelInvokeParamError,
                            "assistant message missing 'content' field",
                        ))
                    }
                }
                _ => Err(build_error(
                    StatusCode::ModelInvokeParamError,
                    format!("unsupported output type for parse: {}", inputs),
                )),
            }
        }

        fn stream_parse(
            &self,
            streaming_inputs: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>>,
        ) -> Pin<Box<dyn Stream<Item = Result<serde_json::Value, BaseError>> + Send>> {
            let parser = ContentExtractor;
            Box::pin(streaming_inputs.map(move |v| parser.parse(&v)))
        }
    }

    #[test]
    fn identity_parser_parse_returns_input() {
        let parser = IdentityParser;
        let input = serde_json::json!({"content": "hello"});
        let out = parser.parse(&input).unwrap();
        assert_eq!(out, input);
    }

    #[test]
    fn identity_parser_stream_passthrough() {
        let parser = IdentityParser;
        let stream: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>> =
            Box::pin(futures::stream::iter(vec![
                serde_json::json!("chunk1"),
                serde_json::json!("chunk2"),
            ]));
        let mut out = parser.stream_parse(stream);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let results: Vec<_> = rt.block_on(async {
            let mut v = vec![];
            while let Some(item) = out.next().await {
                v.push(item.unwrap());
            }
            v
        });
        assert_eq!(results.len(), 2);
        assert_eq!(results[0], serde_json::json!("chunk1"));
        assert_eq!(results[1], serde_json::json!("chunk2"));
    }

    #[test]
    fn content_extractor_parse_object_returns_content() {
        let parser = ContentExtractor;
        let input = serde_json::json!({"role": "assistant", "content": "answer"});
        let out = parser.parse(&input).unwrap();
        assert_eq!(out, serde_json::json!("answer"));
    }

    #[test]
    fn content_extractor_parse_string_returns_string() {
        let parser = ContentExtractor;
        let input = serde_json::json!("plain text");
        let out = parser.parse(&input).unwrap();
        assert_eq!(out, serde_json::json!("plain text"));
    }

    #[test]
    fn content_extractor_parse_object_missing_content_errors() {
        let parser = ContentExtractor;
        let input = serde_json::json!({"role": "assistant"});
        let res = parser.parse(&input);
        assert!(res.is_err());
        assert_eq!(
            res.err().unwrap().status(),
            StatusCode::ModelInvokeParamError
        );
    }

    #[test]
    fn content_extractor_stream_extracts_each_chunk() {
        let parser = ContentExtractor;
        let stream: Pin<Box<dyn Stream<Item = serde_json::Value> + Send>> =
            Box::pin(futures::stream::iter(vec![
                serde_json::json!({"content": "a"}),
                serde_json::json!({"content": "b"}),
            ]));
        let mut out = parser.stream_parse(stream);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let results: Vec<_> = rt.block_on(async {
            let mut v = vec![];
            while let Some(item) = out.next().await {
                v.push(item.unwrap());
            }
            v
        });
        assert_eq!(results.len(), 2);
        assert_eq!(results[0], serde_json::json!("a"));
        assert_eq!(results[1], serde_json::json!("b"));
    }

    #[test]
    fn trait_is_object_safe() {
        // Verify the trait can be used as a trait object (Box<dyn BaseOutputParser>),
        // which is how a registry of parsers would hold them.
        let parser: Box<dyn BaseOutputParser> = Box::new(IdentityParser);
        let input = serde_json::json!({"content": "x"});
        assert_eq!(parser.parse(&input).unwrap(), input);
    }
}
