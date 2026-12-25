use async_trait::async_trait;
use openjiuwen_core::common::exception::{
    build_error, build_error_with_cause, BaseError, StatusCode,
};
use openjiuwen_core::tools::{
    McpClient, McpTaskClientCapabilities, McpToolCard, McpToolResult, SdkMcpClient,
};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};
use tokio::sync::Notify;

#[derive(Default)]
pub(super) struct Fake {
    pub(super) requests: Mutex<Vec<(String, Value)>>,
    connects: AtomicUsize,
    disconnects: AtomicUsize,
    fail_get: AtomicBool,
    fail_lists: AtomicUsize,
    lists: AtomicUsize,
    pause_close: AtomicBool,
    closing: Notify,
    resume_close: Notify,
    tool_generations: Mutex<Vec<(String, usize)>>,
    fail_connect: AtomicBool,
    started: Notify,
    done: Notify,
}

fn connection_failure() -> BaseError {
    build_error_with_cause(
        StatusCode::ToolMcpExecutionError,
        "first transport failure",
        std::io::Error::from(std::io::ErrorKind::ConnectionReset),
    )
}

#[async_trait]
impl McpClient for Fake {
    async fn connect(&self, _: u32, _: f32) -> Result<bool, BaseError> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        if self.fail_connect.load(Ordering::SeqCst) {
            return Err(build_error(
                StatusCode::ToolMcpExecutionError,
                "no recovery",
            ));
        }
        Ok(true)
    }
    async fn disconnect(&self, _: f32) -> Result<bool, BaseError> {
        self.disconnects.fetch_add(1, Ordering::SeqCst);
        if self.pause_close.swap(false, Ordering::SeqCst) {
            self.closing.notify_one();
            self.resume_close.notified().await;
        }
        Ok(true)
    }
    async fn list_tools(&self, _: f32) -> Result<Vec<McpToolCard>, BaseError> {
        let attempt = self.lists.fetch_add(1, Ordering::SeqCst);
        if attempt < self.fail_lists.load(Ordering::SeqCst) {
            return Err(build_error_with_cause(
                StatusCode::ToolMcpExecutionError,
                format!("list attempt {attempt}"),
                std::io::Error::from(std::io::ErrorKind::ConnectionReset),
            ));
        }
        Ok(Vec::new())
    }
    async fn call_tool(&self, name: &str, _: &Value, _: f32) -> Result<McpToolResult, BaseError> {
        self.tool_generations
            .lock()
            .unwrap()
            .push((name.into(), self.connects.load(Ordering::SeqCst)));
        match name {
            "fail" => return Err(connection_failure()),
            "deny" => {
                return Err(build_error(
                    StatusCode::ToolMcpExecutionError,
                    "access denied",
                ))
            }
            "hold" => {
                self.started.notify_one();
                self.done.notified().await;
            }
            _ => {}
        }
        Ok(McpToolResult::Text(name.into()))
    }
    fn server_path(&self) -> &str {
        "fake"
    }
    async fn send_custom_request(
        &self,
        method: &str,
        params: &Value,
        _: f32,
    ) -> Result<Value, BaseError> {
        self.requests
            .lock()
            .unwrap()
            .push((method.into(), params.clone()));
        if method == "tasks/get" && self.fail_get.swap(false, Ordering::SeqCst) {
            return Err(connection_failure());
        }
        Ok(json!({"taskId":"t1","status":"working"}))
    }
}
pub(super) async fn injected(id: &str, ttl: Option<Value>) -> (Arc<SdkMcpClient>, Arc<Fake>) {
    let mut cfg = super::config(id, "http://127.0.0.1:9/mcp");
    if let Some(ttl) = ttl {
        cfg.params.insert("task_ttl_ms".into(), ttl);
    }
    let sdk = SdkMcpClient::from_config(cfg).unwrap();
    let fake = Arc::new(Fake::default());
    sdk.replace_sync_client(fake.clone(), None).await.unwrap();
    (sdk, fake)
}

#[tokio::test]
async fn failed_write_leaves_sibling_alive_and_fences_later_calls() {
    let (sdk, peer) = injected("sdk-hold", None).await;
    let shared = sdk.clone();
    let hold = tokio::spawn(async move { shared.call_tool("hold", &json!({}), 3.).await });
    peer.started.notified().await;
    let failed = sdk.call_tool("fail", &json!({}), 3.).await.unwrap_err();
    assert_eq!(failed.message(), "first transport failure");
    assert_eq!(peer.disconnects.load(Ordering::SeqCst), 0);
    let shared = sdk.clone();
    let later = tokio::spawn(async move { shared.call_tool("later", &json!({}), 3.).await });
    tokio::task::yield_now().await;
    assert!(!later.is_finished());
    peer.done.notify_one();
    assert_eq!(hold.await.unwrap().unwrap().into_string(), "hold");
    assert_eq!(later.await.unwrap().unwrap().into_string(), "later");
    assert_eq!(peer.disconnects.load(Ordering::SeqCst), 1);
    assert_eq!(peer.connects.load(Ordering::SeqCst), 1);
    assert!(sdk.call_tool("deny", &json!({}), 3.).await.is_err());
    assert_eq!(peer.connects.load(Ordering::SeqCst), 1);
    sdk.disconnect(1.).await.unwrap();
}

#[tokio::test]
async fn update_is_single_shot_even_when_following_query_reconnects() {
    let (sdk, peer) = injected("sdk-read", None).await;
    peer.fail_get.store(true, Ordering::SeqCst);
    let result = sdk
        .submit_task_result("t1", &json!({"answer":1}))
        .await
        .unwrap();
    assert_eq!(result.task_id, "t1");
    let calls: Vec<_> = peer
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|(m, _)| m.clone())
        .collect();
    assert_eq!(calls, ["tasks/update", "tasks/get", "tasks/get"]);
    assert_eq!(peer.connects.load(Ordering::SeqCst), 1);
    sdk.disconnect(1.).await.unwrap();
}

#[tokio::test]
async fn failure_to_reconnect_preserves_the_original_failure() {
    let (sdk, peer) = injected("sdk-broken", None).await;
    peer.fail_connect.store(true, Ordering::SeqCst);
    let notified = watch_reconnect(&sdk).await;
    let error = sdk.call_tool("fail", &json!({}), 1.).await.unwrap_err();
    assert_eq!(error.message(), "first transport failure");
    assert_eq!(peer.connects.load(Ordering::SeqCst), 3);
    assert_eq!(notified.load(Ordering::SeqCst), 0);
    assert_eq!(*peer.tool_generations.lock().unwrap(), [("fail".into(), 0)]);
    sdk.disconnect(1.).await.unwrap();
}

async fn watch_reconnect(client: &SdkMcpClient) -> Arc<AtomicUsize> {
    let count = Arc::new(AtomicUsize::new(0));
    let observed = count.clone();
    client
        .set_on_reconnect(Some(Arc::new(move |_| {
            observed.fetch_add(1, Ordering::SeqCst);
        })))
        .await;
    count
}

#[tokio::test]
async fn listing_reconnects_once_and_propagates_the_second_failure() {
    for failures in [1, 2] {
        let (sdk, peer) = injected(&format!("sdk-list-{failures}"), None).await;
        let notified = watch_reconnect(&sdk).await;
        peer.fail_lists.store(failures, Ordering::SeqCst);
        let result = sdk.list_tools(3.).await;
        if failures == 1 {
            assert!(result.unwrap().is_empty());
        } else {
            assert_eq!(result.unwrap_err().message(), "list attempt 1");
        }
        assert_eq!(peer.lists.load(Ordering::SeqCst), 2);
        assert_eq!(peer.connects.load(Ordering::SeqCst), 1);
        assert_eq!(notified.load(Ordering::SeqCst), 1);
        sdk.disconnect(1.).await.unwrap();
    }
}

#[tokio::test]
async fn calls_arriving_during_close_wait_for_the_replacement_session() {
    let (sdk, peer) = injected("sdk-replacement", None).await;
    let notified = watch_reconnect(&sdk).await;
    peer.pause_close.store(true, Ordering::SeqCst);
    let first = sdk.clone();
    let failed = tokio::spawn(async move { first.call_tool("fail", &json!({}), 3.).await });
    tokio::time::timeout(std::time::Duration::from_secs(3), peer.closing.notified())
        .await
        .unwrap();
    let shared = sdk.clone();
    let next = tokio::spawn(async move { shared.call_tool("next", &json!({}), 3.).await });
    tokio::task::yield_now().await;
    assert_eq!(*peer.tool_generations.lock().unwrap(), [("fail".into(), 0)]);
    peer.resume_close.notify_one();
    assert_eq!(
        failed.await.unwrap().unwrap_err().message(),
        "first transport failure"
    );
    assert_eq!(next.await.unwrap().unwrap().into_string(), "next");
    assert_eq!(
        *peer.tool_generations.lock().unwrap(),
        [("fail".into(), 0), ("next".into(), 1)]
    );
    assert_eq!(notified.load(Ordering::SeqCst), 1);
    sdk.disconnect(1.).await.unwrap();
}
