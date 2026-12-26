use super::sdk_mcp_client_reconnect_test::injected;
use openjiuwen_core::tools::{create_client, McpClient, McpTaskClientCapabilities, SdkMcpClient};
use serde_json::json;

#[tokio::test]
async fn task_lifetime_is_frozen_per_client_and_never_injected_into_direct_tools() {
    for (id, input, expected) in [
        ("ttl-default", None, 90000),
        ("ttl-client", Some(json!("1.234e4")), 12340),
    ] {
        let (sdk, peer) = injected(id, input).await;
        sdk.create_task("x", &json!({}), None, 1.).await.unwrap();
        sdk.call_tool_with_meta("x", &json!({}), Some(&json!({"trace":"t"})), 1.)
            .await
            .unwrap();
        {
            let calls = peer.requests.lock().unwrap();
            assert_eq!(calls[0].1["task"]["ttl"], expected);
            assert!(calls[1].1.get("task").is_none());
            assert_eq!(calls[1].1["_meta"]["trace"], "t");
        }
        sdk.disconnect(1.).await.unwrap();
    }
}
#[test]
fn invalid_ttl_does_not_register_or_panic_in_provider_factory() {
    for input in [
        json!(-1),
        json!("0"),
        json!("1.5"),
        json!("9223372036854775808"),
        json!("1e999"),
    ] {
        let mut config = super::config("ttl-invalid", "http://127.0.0.1:9/");
        config.params.insert("task_ttl_ms".into(), input);
        assert!(create_client(config).is_err());
        assert!(SdkMcpClient::registered("ttl-invalid", "").is_none());
    }
}
