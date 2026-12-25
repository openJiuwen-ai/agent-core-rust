use super::{config, http::*, Provider, REGISTRY};
use futures::{StreamExt, TryStreamExt};
use openjiuwen_core::models::{BaseModelClient, ModelRequestConfig, OpenAIModelClient};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

#[tokio::test]
async fn invoke_and_split_stream_share_engine_and_preserve_empty_deltas() {
    let _guard = REGISTRY.lock().await;
    let cancelled = Arc::new(AtomicUsize::new(0));
    let seen = cancelled.clone();
    let engine = FrameworkModelHttpEngine::new(
        Box::new(|view| {
            Box::pin(async move {
                assert_eq!(view["url"], "http://127.0.0.1:9/v1/chat/completions");
                assert_eq!(view["contentType"], "application/json");
                assert_eq!(view["timeout"], 1235);
                let body: Value = serde_json::from_str(view["body"].as_str().unwrap()).unwrap();
                assert_eq!(body["stream"], false);
                assert_eq!(body["model"], "configured");
                assert!(body.get("parser").is_none());
                assert_eq!(body["custom"], 1);
                let response = json!({"choices":[{"message":{"content":"你好"}}],"usage":{"prompt_tokens":4,"completion_tokens":3}});
                Ok(json!({"status":200,"body":response.to_string()}))
            })
        }),
        Box::new(move |_, idle| {
            assert_eq!(idle, Duration::from_secs(2));
            let bytes = concat!(
                ": comment\r\n",
                "data:{\"choices\":[{\"delta\":{\"content\":\"你\"}}]}\r\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\" \\t\"}}]}\n",
                "data:{\"choices\":[{\"finish_reason\":\"stop\"}]}\n",
                "data: [DONE]\n",
                "data: not-json\n"
            );
            let raw = futures::stream::iter(bytes.as_bytes().iter().copied().map(|v| Ok(vec![v])));
            let seen = seen.clone();
            (
                Box::pin(raw),
                ModelHttpCancellation::new(move || {
                    seen.fetch_add(1, Ordering::SeqCst);
                }),
            )
        }),
    );
    register(Arc::new(Provider(Arc::new(engine))));
    let mut req = ModelRequestConfig::new("configured");
    req.extra_fields = Some(json!({"parser":true,"custom":1}));
    assert!(OpenAIModelClient::engine_backed(req.clone(), config(), Duration::ZERO).is_err());
    let client = OpenAIModelClient::engine_backed(req, config(), Duration::from_secs(2)).unwrap();
    clear();
    let result = client.invoke("", &[], None).await.unwrap();
    assert_eq!(result.content, "你好");
    assert_eq!(result.finish_reason.as_deref(), Some("stop"));
    assert_eq!(result.usage_metadata.unwrap().total_tokens, 7);
    let items = client
        .stream("configured", &[], None)
        .try_collect::<Vec<_>>()
        .await
        .unwrap();
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].content.as_deref(), Some("你"));
    assert_eq!(items[1].content.as_deref(), Some(" \t"));
    assert_eq!(items[2].finish_reason.as_deref(), Some("stop"));
    assert_eq!(cancelled.load(Ordering::SeqCst), 1);
    let mut early = client.stream("", &[], None);
    assert!(early.next().await.unwrap().is_ok());
    drop(early);
    assert_eq!(cancelled.load(Ordering::SeqCst), 2);
    drop(client.stream("", &[], None));
    assert_eq!(cancelled.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn configured_model_retains_empty_deltas_and_parser_resets_only_on_success() {
    use openjiuwen_core::models::JsonOutputParser;
    let _guard = REGISTRY.lock().await;
    let engine = FrameworkModelHttpEngine::new(
        Box::new(|_| {
            Box::pin(async move {
                let response = json!({"choices":[{"message":{"content":"{\"n\":3}"}}]});
                Ok(json!({"status":200,"body":response.to_string()}))
            })
        }),
        Box::new(|_, _| {
            let parts = ["{\"n\":", "\n", "  ", "", "1}", "{\"n\":2}"];
            let lines = parts.into_iter().map(|part| {
                let value = json!({"choices":[{"delta":{"content":part}}]});
                Ok(format!("data: {value}\n").into_bytes())
            });
            (
                Box::pin(futures::stream::iter(lines)),
                ModelHttpCancellation::new(|| {}),
            )
        }),
    );
    register(Arc::new(Provider(Arc::new(engine))));
    let make = |name: &str| {
        OpenAIModelClient::engine_backed(
            ModelRequestConfig::new(name),
            config(),
            Duration::from_secs(1),
        )
        .unwrap()
    };
    let named = make("configured");
    let unnamed = make("");
    clear();
    let parser = Arc::new(JsonOutputParser::new());
    let result = named
        .invoke_with_parser("", &[], None, None, parser.as_ref())
        .await
        .unwrap();
    assert_eq!(result.content, r#"{"n":3}"#);
    assert_eq!(result.parser_content, Some(json!({"n":3})));
    let frames = named
        .stream_with_parser("", &[], None, None, parser.clone())
        .try_collect::<Vec<_>>()
        .await
        .unwrap();
    assert_eq!(frames.len(), 6);
    assert_eq!(
        frames
            .iter()
            .map(|c| c.content.as_deref().unwrap())
            .collect::<Vec<_>>(),
        ["{\"n\":", "\n", "  ", "", "1}", "{\"n\":2}"]
    );
    assert!(frames[..4].iter().all(|c| c.parser_content.is_none()));
    assert_eq!(frames[4].parser_content, Some(json!({"n":1})));
    assert_eq!(frames[5].parser_content, Some(json!({"n":2})));
    assert!(frames
        .iter()
        .all(|c| c.usage_metadata.as_ref().unwrap().model_name == "configured"));
    let plain = unnamed
        .stream("", &[], None)
        .try_collect::<Vec<_>>()
        .await
        .unwrap();
    assert_eq!(plain.len(), 5);
    assert_eq!(plain[1].content.as_deref(), Some("\n"));
    assert_eq!(plain[2].content.as_deref(), Some("  "));
    assert_eq!(plain[3].content.as_deref(), Some("1}"));
    assert!(plain.iter().all(|c| c.usage_metadata.is_none()));
}
