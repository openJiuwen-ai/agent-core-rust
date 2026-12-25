//! Duplex capabilities adapter backed by the Rust MCP kernel.
//!
//! Mirrors Java
//! `com.openjiuwen.core.foundation.tool.mcp.client.RustTaskMcpClient`. The
//! Java class is a JNI-layer reflection bridge: it `implements McpClient,
//! McpTaskClientCapabilities` by reflectively invoking the underlying client's
//! `sendCustomRequest` (a method added by agent-core-rust that routes
//! through the rmcp peer). Rust needs no reflection —
//! [`McpClient::send_custom_request`](super::McpClient::send_custom_request)
//! is a real trait method — so this port is a plain delegating wrapper.
//!
//! `McpTaskClient` holds an `Arc<dyn McpClient>` and implements **both**
//! [`McpClient`] (delegating every method to the underlying client) and
//! [`McpTaskClientCapabilities`] (driving the task RPCs via
//! `send_custom_request`, reusing [`mcp_task_json_rpc`]'s wire-codec builders and
//! [`mcp_task_rpc_steps`]'s state helpers). The wire shape is identical to the Java
//! SDK path (`SdkMcpClient`).
//!
//! This is the **fallback** task view for the duplex mcp.task sink: providers
//! whose concrete client implements `McpTaskClientCapabilities` (the
//! `SdkMcpClient` facade for sse / streamable_http) carry that view from the
//! creation point ([`McpClientProvider::create_with_task_view`](crate::tools::mcp::McpClientProvider::create_with_task_view)),
//! and the duplex adapter prefers it. When no task view was carried (stdio /
//! openapi / playwright / custom providers), the adapter wraps the erased
//! `Arc<dyn McpClient>` in this type so the task-capable tool handle
//! ([`McpTaskToolHandle`](crate::tools::mcp::McpTaskToolHandle)) can
//! still drive task RPC without the Java reflection bridge.

use async_trait::async_trait;
use serde_json::Value;

use super::mcp_task_json_rpc::{is_direct_tool_result, parse_task_state};
use super::mcp_task_rpc_steps as rpc_steps;
use super::mcp_task_state::McpTaskState;
use super::DEFAULT_TASK_TTL_MS;
use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::tools::mcp::{McpClient, McpToolCard, McpToolResult};

/// Duplex capabilities adapter backed by a Rust MCP kernel client.
///
/// Construct with [`McpTaskClient::new`] wrapping any `McpClient` that
/// supports `send_custom_request` (the stdio / sse / streamable_http
/// implementations do). The same underlying client is exposed through both
/// the [`McpClient`] and [`crate::tools::McpTaskClientCapabilities`] trait views — rust has
/// no cross-trait downcast, so the wrapper holds the one `Arc<dyn McpClient>`
/// and re-implements both traits against it.
///
/// The wrapped client field is named `client`, matching Java `SdkMcpClient`'s
/// `private McpSyncClient client` — the Java twin that carries the task
/// capabilities.
pub struct McpTaskClient {
    client: std::sync::Arc<dyn McpClient>,
    task_ttl_ms: u64,
}

impl McpTaskClient {
    /// Wrap an underlying Rust MCP client. The client must support
    /// `send_custom_request`; the task methods invoke it for every JSON-RPC.
    pub fn new(client: std::sync::Arc<dyn McpClient>) -> Self {
        Self::with_task_ttl(client, DEFAULT_TASK_TTL_MS)
    }

    pub(crate) fn with_task_ttl(client: std::sync::Arc<dyn McpClient>, task_ttl_ms: u64) -> Self {
        Self {
            client,
            task_ttl_ms,
        }
    }

    /// Shared reference to the underlying client (for callers that need the
    /// raw `McpClient` view, e.g. to register the same client under both
    /// trait views).
    pub fn client(&self) -> &std::sync::Arc<dyn McpClient> {
        &self.client
    }
}

#[async_trait]
impl McpClient for McpTaskClient {
    async fn connect(&self, retry_times: u32, timeout: f32) -> Result<bool, BaseError> {
        self.client.connect(retry_times, timeout).await
    }

    async fn disconnect(&self, timeout: f32) -> Result<bool, BaseError> {
        self.client.disconnect(timeout).await
    }

    async fn list_tools(&self, timeout: f32) -> Result<Vec<McpToolCard>, BaseError> {
        self.client.list_tools(timeout).await
    }

    async fn call_tool(
        &self,
        tool_name: &str,
        arguments: &Value,
        timeout: f32,
    ) -> Result<McpToolResult, BaseError> {
        self.client.call_tool(tool_name, arguments, timeout).await
    }

    async fn get_tool_info(
        &self,
        tool_name: &str,
        timeout: f32,
    ) -> Result<Option<McpToolCard>, BaseError> {
        self.client.get_tool_info(tool_name, timeout).await
    }

    async fn list_resources(&self, timeout: f32) -> Result<Vec<Value>, BaseError> {
        self.client.list_resources(timeout).await
    }

    async fn read_resource(&self, uri: &str, timeout: f32) -> Result<Vec<Value>, BaseError> {
        self.client.read_resource(uri, timeout).await
    }

    fn server_path(&self) -> &str {
        self.client.server_path()
    }

    async fn send_custom_request(
        &self,
        method: &str,
        params: &Value,
        timeout: f32,
    ) -> Result<Value, BaseError> {
        self.client
            .send_custom_request(method, params, timeout)
            .await
    }
}

#[async_trait]
impl super::McpTaskClientCapabilities for McpTaskClient {
    /// Call a tool with optional request `_meta` (task-augmented `tools/call`).
    /// Mirrors Java `SdkMcpClient.callTool` (the Java twin has no
    /// `McpTaskRpcSteps.callTool` either — it drives `callToolOnce` inline).
    /// A direct `CallToolResult` is returned as-is; otherwise the task state's
    /// `finalResult` is returned.
    async fn call_tool_with_meta(
        &self,
        tool_name: &str,
        arguments: &Value,
        meta: Option<&Value>,
        timeout: f32,
    ) -> Result<Value, BaseError> {
        let mut params = serde_json::json!({"name":tool_name,"arguments":arguments});
        if let Some(value) = meta.filter(|v| v.as_object().is_some_and(|m| !m.is_empty())) {
            params["_meta"] = value.clone();
        }
        let response = rpc_steps::normalize_response(
            self.client
                .send_custom_request("tools/call", &params, timeout)
                .await?,
        );
        if is_direct_tool_result(&response) {
            return Ok(response);
        }
        let state = parse_task_state(&response)
            .map_err(|e| build_error(StatusCode::ToolMcpExecutionError, e))?;
        Ok(state.final_result.unwrap_or_default())
    }

    /// Create a task (task-augmented `tools/call`) and return the initial
    /// state. Mirrors Java `SdkMcpClient.createTask` delegating to
    /// `McpTaskRpcSteps.createTask` — the single implementation.
    async fn create_task(
        &self,
        tool_name: &str,
        arguments: &Value,
        meta: Option<&Value>,
        timeout: f32,
    ) -> Result<McpTaskState, BaseError> {
        rpc_steps::create_task_with_ttl(
            self.client.as_ref(),
            tool_name,
            arguments,
            meta,
            timeout,
            self.task_ttl_ms,
        )
        .await
    }

    /// Fetch the current state of a task (`tasks/get`). Mirrors Java
    /// `SdkMcpClient.getTask` delegating to `McpTaskRpcSteps.getTask`
    /// (always `NO_TIMEOUT`).
    async fn get_task(&self, task_id: &str) -> Result<McpTaskState, BaseError> {
        rpc_steps::get_task(self.client.as_ref(), task_id).await
    }

    /// Submit a task result / elicitation response (`tasks/update`) and return
    /// the updated state. Mirrors Java `SdkMcpClient.submitTaskResult`:
    /// `McpTaskRpcSteps.submitTaskUpdate` then `McpTaskRpcSteps.getTask`.
    async fn submit_task_result(
        &self,
        task_id: &str,
        response_payload: &Value,
    ) -> Result<McpTaskState, BaseError> {
        rpc_steps::submit_task_update(self.client.as_ref(), task_id, response_payload).await?;
        self.get_task(task_id).await
    }

    /// Fetch the final `CallToolResult` for a completed task. Mirrors Java
    /// `SdkMcpClient.fetchFinalResult`: poll state via `tasks/get` first, then
    /// `McpTaskRpcSteps.fetchFinalResult(client, state)` — failed/cancelled
    /// folds to an `isError` result, an inlined `final_result` wins over a
    /// `tasks/result` round-trip.
    async fn fetch_final_result(&self, task_id: &str) -> Result<Value, BaseError> {
        let task = self.get_task(task_id).await?;
        rpc_steps::fetch_final_result(self.client.as_ref(), &task).await
    }
}

#[cfg(test)]
mod tests {
    use super::super::mcp_task_status::McpTaskStatus;
    use super::super::McpTaskClientCapabilities;
    use super::*;
    use crate::tools::mcp::NO_TIMEOUT;
    use async_trait::async_trait;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    /// In-memory MCP client that records every `send_custom_request` call and
    /// returns scripted responses. Implements the full `McpClient` trait.
    struct FakeClient {
        server_path: String,
        responses: Mutex<Vec<Value>>,
        calls: Mutex<Vec<(String, Value, f32)>>,
    }

    impl FakeClient {
        fn new(server_path: &str, responses: Vec<Value>) -> Self {
            Self {
                server_path: server_path.to_string(),
                responses: Mutex::new(responses),
                calls: Mutex::new(Vec::new()),
            }
        }

        fn next_response(&self) -> Value {
            self.responses
                .lock()
                .expect("responses mutex poisoned")
                .pop()
                .map(|v| v)
                .unwrap_or_else(|| json!({}))
        }

        fn calls(&self) -> Vec<(String, Value, f32)> {
            self.calls.lock().expect("calls mutex poisoned").clone()
        }
    }

    #[async_trait]
    impl McpClient for FakeClient {
        async fn connect(&self, _retry: u32, _t: f32) -> Result<bool, BaseError> {
            Ok(true)
        }
        async fn disconnect(&self, _t: f32) -> Result<bool, BaseError> {
            Ok(true)
        }
        async fn list_tools(&self, _t: f32) -> Result<Vec<McpToolCard>, BaseError> {
            Ok(Vec::new())
        }
        async fn call_tool(
            &self,
            _n: &str,
            _a: &Value,
            _t: f32,
        ) -> Result<McpToolResult, BaseError> {
            Ok(McpToolResult::Text("ok".to_string()))
        }
        fn server_path(&self) -> &str {
            &self.server_path
        }
        async fn send_custom_request(
            &self,
            method: &str,
            params: &Value,
            timeout: f32,
        ) -> Result<Value, BaseError> {
            self.calls.lock().expect("calls mutex poisoned").push((
                method.to_string(),
                params.clone(),
                timeout,
            ));
            Ok(self.next_response())
        }
    }

    /// Build a `McpTaskClient` over a fresh `FakeClient`, returning both so
    /// tests can inspect the recorded `send_custom_request` calls via the
    /// typed `Arc<FakeClient>` handle (no cross-trait downcast needed).
    fn make_client(responses: Vec<Value>) -> (McpTaskClient, Arc<FakeClient>) {
        let fake = Arc::new(FakeClient::new("test-server", responses));
        let client = McpTaskClient::new(Arc::clone(&fake) as Arc<dyn McpClient>);
        (client, fake)
    }

    #[test]
    fn delegates_mcp_client_server_path() {
        let (c, _fake) = make_client(vec![]);
        assert_eq!(c.server_path(), "test-server");
        assert_eq!(c.client().server_path(), "test-server");
    }

    #[tokio::test]
    async fn create_task_sends_tools_call_with_task_meta_and_ttl() {
        // tasks/get-style create response with a real task state.
        let state = json!({
            "taskId": "task-1",
            "status": "working",
            "pollIntervalMs": 1000,
        });
        let (c, fake) = make_client(vec![state]);
        let st = c
            .create_task("nav", &json!({"q": "x"}), None, 5.0)
            .await
            .expect("create_task");
        assert_eq!(st.task_id, "task-1");
        assert_eq!(st.status, McpTaskStatus::Working);
        // Verify the recorded call: method + task meta + ttl.
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "tools/call");
        assert_eq!(calls[0].1["name"], json!("nav"));
        assert_eq!(calls[0].1["task"]["ttl"], json!(DEFAULT_TASK_TTL_MS));
        assert!(calls[0].1["_meta"].is_object());
        assert_eq!(calls[0].2, 5.0);
    }

    #[tokio::test]
    async fn configured_task_lifetime_reaches_the_wire_without_changing_rpc_timeout() {
        assert_eq!(DEFAULT_TASK_TTL_MS, 90_000);
        let (_, fake) = make_client(vec![json!({"taskId":"custom","status":"working"})]);
        let client = McpTaskClient::with_task_ttl(fake.clone(), 13456);
        client
            .create_task("nav", &json!({}), None, 2.0)
            .await
            .unwrap();
        let calls = fake.calls();
        assert_eq!(calls[0].1["task"]["ttl"], 13456);
        assert_eq!(calls[0].2, 2.0);
    }

    #[tokio::test]
    async fn create_task_folds_direct_tool_result_to_completed_state() {
        // A direct CallToolResult (no taskId) folds to a terminal completed
        // state with a synthetic `direct-` id.
        let (c, _fake) = make_client(vec![json!({"content":[{"type":"text","text":"hi"}]})]);
        let st = c.create_task("nav", &json!({}), None, 5.0).await.unwrap();
        assert_eq!(st.status, McpTaskStatus::Completed);
        assert!(st.task_id.starts_with("direct-"));
    }
    #[tokio::test]
    async fn get_task_sends_tasks_get_with_no_timeout() {
        let state = json!({"taskId":"t2","status":"completed"});
        let (c, fake) = make_client(vec![state]);
        let st = c.get_task("t2").await.expect("get_task");
        assert_eq!(st.task_id, "t2");
        assert_eq!(st.status, McpTaskStatus::Completed);
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "tasks/get");
        assert_eq!(calls[0].1["taskId"], json!("t2"));
        assert_eq!(calls[0].2, NO_TIMEOUT);
    }

    #[tokio::test]
    async fn submit_task_result_sends_update_then_get() {
        // submitTaskResult: tasks/update then getTask — two sends, two pops.
        // The fake pops from the back, so index 1 is popped first.
        let (c, fake) = make_client(vec![
            json!({"taskId":"t3","status":"completed"}), // popped 2nd (getTask)
            json!({}),                                   // popped 1st (update ack)
        ]);
        let st = c
            .submit_task_result("t3", &json!({"k":"v"}))
            .await
            .expect("submit");
        assert_eq!(st.task_id, "t3");
        assert_eq!(st.status, McpTaskStatus::Completed);
        let calls = fake.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "tasks/update");
        assert_eq!(calls[0].1["taskId"], json!("t3"));
        assert_eq!(calls[0].1["inputResponses"]["k"], json!("v"));
        assert_eq!(calls[1].0, "tasks/get");
        assert_eq!(calls[1].2, NO_TIMEOUT);
    }

    #[tokio::test]
    async fn fetch_final_result_polls_state_then_falls_back_to_tasks_result() {
        // Java fetchFinalResult: tasks/get first, then tasks/result when the
        // state carries no inlined final_result. Empty result response ->
        // to_call_tool_result yields an error result.
        let (c, fake) = make_client(vec![
            json!({}),                                   // popped 2nd (tasks/result)
            json!({"taskId":"t4","status":"completed"}), // popped 1st (tasks/get)
        ]);
        let r = c.fetch_final_result("t4").await.unwrap();
        assert_eq!(r["isError"], json!(true));
        assert!(r["content"][0]["text"].as_str().unwrap().contains("Empty"));
        let calls = fake.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "tasks/get");
        assert_eq!(calls[0].2, NO_TIMEOUT);
        assert_eq!(calls[1].0, "tasks/result");
        assert_eq!(calls[1].2, NO_TIMEOUT);
    }

    #[tokio::test]
    async fn fetch_final_result_prefers_inlined_final_result() {
        // A state carrying an inlined final_result skips the tasks/result
        // round-trip (Java fetchFinalResult prefers the inlined value).
        let state = json!({"taskId":"t5","status":"completed","result":{"content":[{"type":"text","text":"done"}]}});
        let (c, fake) = make_client(vec![state]);
        let r = c.fetch_final_result("t5").await.unwrap();
        assert_eq!(r["content"][0]["text"], json!("done"));
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "tasks/get");
    }

    #[tokio::test]
    async fn fetch_final_result_folds_failed_state_to_error_result() {
        // failed/cancelled states fold to an isError result without any
        // tasks/result round-trip (Java fetchFinalResult).
        let state = json!({"taskId":"t6","status":"failed","statusMessage":"boom"});
        let (c, fake) = make_client(vec![state]);
        let r = c.fetch_final_result("t6").await.unwrap();
        assert_eq!(r["isError"], json!(true));
        assert_eq!(r["content"][0]["text"], json!("boom"));
        let calls = fake.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "tasks/get");
    }

    #[tokio::test]
    async fn call_tool_with_meta_returns_direct_result_unchanged() {
        let direct = json!({"content":[{"type":"text","text":"hello"}]});
        let (c, _fake) = make_client(vec![direct.clone()]);
        let r = c
            .call_tool_with_meta("nav", &json!({}), None, 5.0)
            .await
            .unwrap();
        assert_eq!(r, direct);
    }

    #[tokio::test]
    async fn call_tool_with_meta_returns_final_result_for_task_state() {
        let state = json!({"taskId":"t5","status":"completed","result":{"content":[{"type":"text","text":"done"}]}});
        let (c, _fake) = make_client(vec![state]);
        let r = c
            .call_tool_with_meta("nav", &json!({}), None, 5.0)
            .await
            .unwrap();
        assert_eq!(r["content"][0]["text"], json!("done"));
    }

    #[tokio::test]
    async fn submit_task_result_propagates_parse_error() {
        // Malformed update ack + malformed getTask response (empty taskId).
        let (c, _fake) = make_client(vec![
            json!({"taskId":"","status":"completed"}),
            json!({"taskId":"","status":"completed"}),
        ]);
        let res = c.submit_task_result("t6", &json!({})).await;
        assert!(res.is_err());
    }
}
