//! A2A 接口测试共享夹具。
//!
//! 只使用 `openjiuwen_core::a2a::server` 的公开门面：`serve_with_listener`、
//! `AgentExecutor`、`ExecutorContext`、`StreamResponse` 及 A2A wire 类型。
//! 每个集成测试二进制通过 `base_url()` 启动一个进程内 LF axum 服务。

#![allow(dead_code)]

use futures::stream::{self, BoxStream, StreamExt};
use std::sync::Arc;
use openjiuwen_core::a2a::server::{
    serve_with_listener, A2AError, AgentCapabilities, AgentCard, AgentExecutor, AgentInterface,
    AgentSkill, Artifact, ExecutorContext, Message, Part, Role, StreamResponse, Task,
    TaskArtifactUpdateEvent, TaskState, TaskStatus, TaskStatusUpdateEvent,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

pub const RPC_PATH: &str = "/a2a/jsonrpc/";
pub const CARD_PATH: &str = "/.well-known/agent-card.json";

/// 每个测试独立持有的进程内 A2A 服务。
///
/// 静态 `OnceCell` 会在首个 `#[tokio::test]` 的 runtime 结束时失效，因此按测试
/// 启动独立 server；`Drop` 时发送 shutdown 并 abort 任务。
pub struct TestServer {
    pub base: String,
    shutdown: Option<oneshot::Sender<()>>,
    handle: JoinHandle<()>,
}

impl TestServer {
    pub async fn start() -> Self {
        Self::start_with(TestExecutor).await
    }

    /// 启动带 InMemoryPushConfigStore 的 server，用于 A2A-06~09 推送配置 CRUD。
    pub async fn start_push() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let card = test_card(&format!("{base}{RPC_PATH}"));
        let handler = Arc::new(
            a2a_server::DefaultRequestHandler::new(
                TestExecutor,
                a2a_server::InMemoryTaskStore::default(),
            )
            .with_push_config_store(a2a_server::InMemoryPushConfigStore::default()),
        );
        let jsonrpc = a2a_server::jsonrpc::jsonrpc_router(handler);
        let app = axum::Router::new()
            .nest(RPC_PATH, jsonrpc)
            .merge(a2a_server::agent_card::agent_card_router(Arc::new(
                a2a_server::StaticAgentCard::new(card),
            )));
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
        });
        for _ in 0..100 {
            if TcpStream::connect(addr).await.is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        Self {
            base,
            shutdown: Some(shutdown_tx),
            handle,
        }
    }

    pub async fn start_with<E: AgentExecutor>(executor: E) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}");
        let card = test_card(&format!("{base}{RPC_PATH}"));
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let handle = tokio::spawn(async move {
            let _ = serve_with_listener(
                card,
                executor,
                listener,
                async move {
                    let _ = shutdown_rx.await;
                },
                None,
            )
            .await;
        });
        // 等待监听端口可连接，避免首个请求撞上未就绪的 server。
        for _ in 0..100 {
            if TcpStream::connect(addr).await.is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        Self {
            base,
            shutdown: Some(shutdown_tx),
            handle,
        }
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        self.handle.abort();
    }
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("build reqwest client")
}

pub fn rpc_url(base: &str) -> String {
    format!("{base}{RPC_PATH}")
}

pub fn card_url(base: &str) -> String {
    format!("{base}{CARD_PATH}")
}

pub async fn post_json(base: &str, body: &Value) -> reqwest::Response {
    post_json_at(base, RPC_PATH, body).await
}

pub async fn post_json_at(base: &str, path: &str, body: &Value) -> reqwest::Response {
    client()
        .post(format!("{base}{path}"))
        .header("content-type", "application/json")
        .json(body)
        .send()
        .await
        .expect("send json request")
}

pub async fn post_raw(
    base: &str,
    path: &str,
    content_type: Option<&str>,
    body: impl Into<reqwest::Body>,
) -> reqwest::Response {
    let mut req = client().post(format!("{base}{path}")).body(body.into());
    if let Some(ct) = content_type {
        req = req.header("content-type", ct);
    }
    req.send().await.expect("send raw request")
}

pub async fn get_card(base: &str) -> reqwest::Response {
    client()
        .get(card_url(base))
        .send()
        .await
        .expect("get agent card")
}

pub async fn post_sse(
    base: &str,
    body: &Value,
) -> (reqwest::StatusCode, reqwest::header::HeaderMap, String) {
    let resp = client()
        .post(rpc_url(base))
        .header("content-type", "application/json")
        .json(body)
        .send()
        .await
        .expect("send sse request");
    let status = resp.status();
    let headers = resp.headers().clone();
    let raw = resp.text().await.expect("read sse body");
    (status, headers, raw)
}

/// 解析 SSE `data:` 帧为 JSON 对象。
pub fn parse_sse_frames(raw: &str) -> Vec<Value> {
    raw.lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(|s| serde_json::from_str(s).ok())
        .collect()
}

/// 读取至少 `min_frames` 个 SSE data 帧后主动断开（用于不会自行结束的订阅流）。
pub async fn post_sse_first_frames(
    base: &str,
    body: &Value,
    min_frames: usize,
) -> (reqwest::StatusCode, reqwest::header::HeaderMap, String) {
    let resp = client()
        .post(rpc_url(base))
        .header("content-type", "application/json")
        .json(body)
        .send()
        .await
        .expect("send sse request");
    let status = resp.status();
    let headers = resp.headers().clone();
    let mut stream = resp.bytes_stream();
    let mut raw = String::new();
    loop {
        match tokio::time::timeout(std::time::Duration::from_secs(2), stream.next()).await {
            Ok(Some(Ok(chunk))) => {
                raw.push_str(&String::from_utf8_lossy(&chunk));
                if parse_sse_frames(&raw).len() >= min_frames {
                    break;
                }
            }
            _ => break,
        }
    }
    drop(stream);
    (status, headers, raw)
}

/// 通过 SendMessage 创建一个已完成任务，返回 taskId。
pub async fn create_task(base: &str) -> String {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 9001,
        "method": "SendMessage",
        "params": {
            "message": {
                "messageId": "m-support",
                "role": "ROLE_USER",
                "parts": [{"text": "hi"}]
            }
        }
    });
    let resp = post_json(base, &body).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK, "create_task status");
    let v: Value = resp.json().await.expect("create_task json");
    v["result"]["task"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("create_task no task id: {v}"))
        .to_string()
}

pub fn test_card(endpoint: &str) -> AgentCard {
    AgentCard {
        name: "rust-a2a-test".to_string(),
        description: "A2A interface test card".to_string(),
        version: "1.0.0".to_string(),
        supported_interfaces: vec![AgentInterface::new(endpoint, "JSONRPC")],
        capabilities: AgentCapabilities {
            streaming: Some(true),
            ..Default::default()
        },
        default_input_modes: vec!["text".to_string()],
        default_output_modes: vec!["text".to_string()],
        skills: vec![AgentSkill {
            id: "echo".to_string(),
            name: "Echo".to_string(),
            description: "Echo skill".to_string(),
            tags: vec!["echo".to_string()],
            examples: None,
            input_modes: None,
            output_modes: None,
            security_requirements: None,
        }],
        provider: None,
        documentation_url: None,
        icon_url: None,
        security_schemes: None,
        security_requirements: None,
        signatures: None,
    }
}

/// 最小 Echo 执行器：返回已完成任务；取消返回 CANCELED。
pub struct TestExecutor;

impl AgentExecutor for TestExecutor {
    fn execute(
        &self,
        ctx: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let history = ctx.message.clone().unwrap_or_else(|| Message {
            message_id: "m-history".to_string(),
            context_id: Some(ctx.context_id.clone()),
            task_id: Some(ctx.task_id.clone()),
            role: Role::User,
            parts: vec![Part::text("hi")],
            metadata: None,
            extensions: None,
            reference_task_ids: None,
        });
        let task = Task {
            id: ctx.task_id,
            context_id: ctx.context_id,
            status: TaskStatus {
                state: TaskState::Completed,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: Some(vec![history]),
            metadata: None,
        };
        Box::pin(stream::once(async move { Ok(StreamResponse::Task(task)) }))
    }

    fn cancel(&self, ctx: ExecutorContext) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task = Task {
            id: ctx.task_id,
            context_id: ctx.context_id,
            status: TaskStatus {
                state: TaskState::Canceled,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        Box::pin(stream::once(async move { Ok(StreamResponse::Task(task)) }))
    }
}

/// 慢执行器：先返回 Working 任务，随后保持打开；用于 CancelTask / SubscribeToTask。
pub struct SlowExecutor;

impl AgentExecutor for SlowExecutor {
    fn execute(
        &self,
        ctx: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task = Task {
            id: ctx.task_id,
            context_id: ctx.context_id,
            status: TaskStatus {
                state: TaskState::Working,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        Box::pin(
            stream::once(async move { Ok(StreamResponse::Task(task)) }).chain(stream::pending()),
        )
    }

    fn cancel(&self, ctx: ExecutorContext) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task = Task {
            id: ctx.task_id,
            context_id: ctx.context_id,
            status: TaskStatus {
                state: TaskState::Canceled,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        Box::pin(stream::once(async move { Ok(StreamResponse::Task(task)) }))
    }
}

/// 流式执行器：Working → artifactUpdate(_chunk) → Completed task。
pub struct StreamingExecutor;

impl AgentExecutor for StreamingExecutor {
    fn execute(
        &self,
        ctx: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task_id = ctx.task_id;
        let context_id = ctx.context_id;
        let working = TaskStatusUpdateEvent {
            task_id: task_id.clone(),
            context_id: context_id.clone(),
            status: TaskStatus {
                state: TaskState::Working,
                message: None,
                timestamp: None,
            },
            metadata: None,
        };
        let artifact = TaskArtifactUpdateEvent {
            task_id: task_id.clone(),
            context_id: context_id.clone(),
            artifact: Artifact {
                artifact_id: "echo_chunk".to_string(),
                name: Some("echo".to_string()),
                description: None,
                parts: vec![Part::text("hi")],
                metadata: Some(HashMap::from([("status".to_string(), json!(9))])),
                extensions: None,
            },
            append: None,
            last_chunk: Some(true),
            metadata: None,
        };
        let completed = Task {
            id: task_id,
            context_id,
            status: TaskStatus {
                state: TaskState::Completed,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        Box::pin(stream::iter(vec![
            Ok(StreamResponse::StatusUpdate(working)),
            Ok(StreamResponse::ArtifactUpdate(artifact)),
            Ok(StreamResponse::Task(completed)),
        ]))
    }

    fn cancel(&self, ctx: ExecutorContext) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task = Task {
            id: ctx.task_id,
            context_id: ctx.context_id,
            status: TaskStatus {
                state: TaskState::Canceled,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        Box::pin(stream::once(async move { Ok(StreamResponse::Task(task)) }))
    }
}

/// 失败执行器：execute 直接返回 Err，用于流内错误 / -32603。
pub struct FailExecutor;

impl AgentExecutor for FailExecutor {
    fn execute(
        &self,
        _ctx: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        Box::pin(stream::once(async move {
            Err(A2AError::internal("intentional failure"))
        }))
    }

    fn cancel(&self, _ctx: ExecutorContext) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        Box::pin(stream::once(async move {
            Err(A2AError::internal("intentional failure"))
        }))
    }
}

/// 通过 SendMessage + returnImmediately 创建一个 Working 任务，返回 taskId。
pub async fn create_working_task(base: &str) -> String {
    create_working_task_inner(base).await
}

async fn create_working_task_inner(base: &str) -> String {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 9002,
        "method": "SendMessage",
        "params": {
            "message": {
                "messageId": "m-working",
                "role": "ROLE_USER",
                "parts": [{"text": "hi"}]
            },
            "configuration": {"returnImmediately": true}
        }
    });
    let resp = post_json(base, &body).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK, "create_working_task status");
    let v: Value = resp.json().await.expect("create_working_task json");
    v["result"]["task"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("create_working_task no task id: {v}"))
        .to_string()
}

/// P0 输入回显字段：SendMessage 后 GetTask，比对 history 最后一条消息。
#[derive(Clone, Copy)]
pub enum EchoField {
    MessageId,
    Role,
    PartsLen,
    PartText,
    PartUrl,
    PartFilename,
    PartMediaType,
    ContextId,
    TaskId,
}

/// 表驱动用例的预期类型。
#[derive(Clone, Copy)]
pub enum Expect {
    OkTask,
    OkTaskOrMessage,
    OkTaskId,
    OkTasks,
    OkTasksEmpty,
    OkPageSize,
    OkNull,
    OkUrl,
    OkConfig,
    OkConfigs,
    OkAny,
    Echo(EchoField),
    OkCanceled,
    Sse,
    SseFirstTask,
    Error(i64),
    Http(u16),
    Skip,
}

pub struct Case {
    pub tc: &'static str,
    pub body: &'static str,
    pub expect: Expect,
}

#[derive(Default, Clone)]
pub struct Ids {
    pub known: Option<String>,
    pub working: Option<String>,
    pub canceled: Option<String>,
}

fn resolve_value(v: &mut Value, ids: &Ids) {
    match v {
        Value::String(s) => {
            let replacement = match s.as_str() {
                "<known_task_id>" | "<completed_task_id>" | "<task_with_history>" | "<task_id>" => {
                    ids.known.clone()
                }
                "<config_id>" => Some("cfg-1".to_string()),
                "<working_task_id>" => ids.working.clone(),
                "<canceled_task_id>" => ids.canceled.clone(),
                _ => None,
            };
            if let Some(r) = replacement {
                *s = r;
            }
        }
        Value::Array(a) => {
            for x in a {
                resolve_value(x, ids);
            }
        }
        Value::Object(m) => {
            for x in m.values_mut() {
                resolve_value(x, ids);
            }
        }
        _ => {}
    }
}

pub fn resolve(body: &str, ids: &Ids) -> Value {
    let mut v: Value = serde_json::from_str(body).expect("case body is valid json");
    resolve_value(&mut v, ids);
    v
}

pub async fn run_cases(base: &str, cases: &[Case], ids: &Ids) {
    let mut failures: Vec<String> = Vec::new();
    for c in cases {
        if matches!(c.expect, Expect::Skip) {
            continue;
        }
        let body = resolve(c.body, ids);
        let resp = post_json(base, &body).await;
        let status = resp.status();
        let v: Value = resp.json().await.unwrap_or(Value::Null);
        let ok = match c.expect {
            Expect::Error(code) => {
                status == reqwest::StatusCode::OK
                    && v["error"]["code"].as_i64() == Some(code)
            }
            Expect::Http(expected) => status.as_u16() == expected,
            Expect::OkTask => {
                let t = &v["result"]["task"];
                status == reqwest::StatusCode::OK
                    && v["error"].is_null()
                    && t["id"].as_str().is_some_and(|s| !s.is_empty())
                    && t["contextId"].as_str().is_some_and(|s| !s.is_empty())
                    && !t["status"]["state"].is_null()
            }
            Expect::OkTaskOrMessage => {
                let t = &v["result"]["task"];
                let m = &v["result"]["message"];
                let task_ok = t["id"].as_str().is_some_and(|s| !s.is_empty())
                    && t["contextId"].as_str().is_some_and(|s| !s.is_empty())
                    && !t["status"]["state"].is_null();
                let message_ok = m["messageId"].as_str().is_some_and(|s| !s.is_empty());
                status == reqwest::StatusCode::OK
                    && v["error"].is_null()
                    && (task_ok || message_ok)
            }
            Expect::OkTaskId => {
                let id = v["result"]["task"]["id"]
                    .as_str()
                    .or_else(|| v["result"]["id"].as_str());
                let ctx = v["result"]["task"]["contextId"]
                    .as_str()
                    .or_else(|| v["result"]["contextId"].as_str());
                let state = if v["result"]["task"].is_object() {
                    &v["result"]["task"]["status"]["state"]
                } else {
                    &v["result"]["status"]["state"]
                };
                status == reqwest::StatusCode::OK
                    && v["error"].is_null()
                    && id.is_some_and(|s| !s.is_empty())
                    && ctx.is_some_and(|s| !s.is_empty())
                    && !state.is_null()
            }
            Expect::OkTasks => {
                let tasks = &v["result"]["tasks"];
                let valid = tasks.is_null()
                    || tasks.as_array().is_some_and(|a| {
                        a.iter().all(|t| {
                            t["id"].as_str().is_some_and(|s| !s.is_empty())
                                && !t["status"]["state"].is_null()
                        })
                    });
                status == reqwest::StatusCode::OK && v["error"].is_null() && valid
            }
            Expect::OkPageSize => {
                let tasks = &v["result"]["tasks"];
                let valid_tasks = tasks.is_null()
                    || tasks.as_array().is_some_and(|a| {
                        a.iter().all(|t| {
                            t["id"].as_str().is_some_and(|s| !s.is_empty())
                                && !t["status"]["state"].is_null()
                        })
                    });
                status == reqwest::StatusCode::OK
                    && v["error"].is_null()
                    && v["result"]["pageSize"].as_i64().is_some_and(|n| n > 0)
                    && valid_tasks
            }
            Expect::OkTasksEmpty => {
                let empty = v["result"]["tasks"].is_null()
                    || v["result"]["tasks"]
                        .as_array()
                        .is_some_and(|a| a.is_empty());
                status == reqwest::StatusCode::OK && v["error"].is_null() && empty
            }
            Expect::OkNull => {
                status == reqwest::StatusCode::OK
                    && v["error"].is_null()
                    && (v["result"].is_null() || v["result"] == json!({}))
            }
            Expect::OkUrl => {
                status == reqwest::StatusCode::OK
                    && v["error"].is_null()
                    && v["result"]["url"].as_str().is_some_and(|s| !s.is_empty())
                    && (v["result"]["id"].as_str().is_some_and(|s| !s.is_empty())
                        || v["result"]["taskId"].as_str().is_some_and(|s| !s.is_empty()))
            }
            Expect::OkConfig => {
                status == reqwest::StatusCode::OK
                    && v["error"].is_null()
                    && v["result"]["id"].as_str().is_some_and(|s| !s.is_empty())
                    && (v["result"]["taskId"].as_str().is_some_and(|s| !s.is_empty())
                        || v["result"]["url"].as_str().is_some_and(|s| !s.is_empty()))
            }
            Expect::OkConfigs => {
                status == reqwest::StatusCode::OK
                    && v["error"].is_null()
                    && (v["result"]["configs"].is_array() || v["result"]["configs"].is_null())
            }
            Expect::OkAny => {
                status == reqwest::StatusCode::OK
                    && v["error"].is_null()
                    && !v["result"].is_null()
            }
            Expect::Echo(field) => {
                if status != reqwest::StatusCode::OK || !v["error"].is_null() {
                    false
                } else {
                    let input_msg = &body["params"]["message"];
                    match (v["result"]["task"]["id"].as_str(), field) {
                        (Some(_), EchoField::ContextId) => {
                            let want = input_msg["contextId"]
                                .as_str()
                                .filter(|s| !s.is_empty());
                            want.is_none()
                                || v["result"]["task"]["contextId"].as_str() == want
                        }
                        (Some(_), EchoField::TaskId) => {
                            let want = input_msg["taskId"].as_str().filter(|s| !s.is_empty());
                            want.is_none()
                                || v["result"]["task"]["id"].as_str() == want
                        }
                        (Some(tid), _) => {
                            let resp2 = post_json(
                                base,
                                &json!({
                                    "jsonrpc": "2.0",
                                    "id": 999999,
                                    "method": "GetTask",
                                    "params": {"id": tid}
                                }),
                            )
                            .await;
                            let v2: Value = resp2.json().await.unwrap_or(Value::Null);
                            let hist =
                                v2["result"]["history"].as_array().and_then(|a| a.last());
                            match (hist, field) {
                                (Some(h), EchoField::MessageId) => {
                                    h["messageId"].as_str().unwrap_or("")
                                        == input_msg["messageId"].as_str().unwrap_or("")
                                }
                                (Some(h), EchoField::Role) => {
                                    let role_name = |v: &Value| -> String {
                                        match v.as_str() {
                                            Some(s) => s.to_string(),
                                            None => match v.as_i64() {
                                                Some(0) => "ROLE_UNSPECIFIED".to_string(),
                                                Some(1) => "ROLE_USER".to_string(),
                                                Some(2) => "ROLE_AGENT".to_string(),
                                                _ => String::new(),
                                            },
                                        }
                                    };
                                    role_name(&h["role"]) == role_name(&input_msg["role"])
                                }
                                (Some(h), EchoField::PartsLen) => {
                                    h["parts"].as_array().map_or(0, |a| a.len())
                                        == input_msg["parts"].as_array().map_or(0, |a| a.len())
                                }
                                (Some(h), EchoField::PartText) => {
                                    h["parts"][0]["text"].as_str().unwrap_or("")
                                        == input_msg["parts"][0]["text"]
                                            .as_str()
                                            .unwrap_or("")
                                }
                                (Some(h), EchoField::PartUrl) => {
                                    h["parts"][0]["url"].as_str().unwrap_or("")
                                        == input_msg["parts"][0]["url"].as_str().unwrap_or("")
                                }
                                (Some(h), EchoField::PartFilename) => {
                                    h["parts"][0]["filename"].as_str().unwrap_or("")
                                        == input_msg["parts"][0]["filename"]
                                            .as_str()
                                            .unwrap_or("")
                                }
                                (Some(h), EchoField::PartMediaType) => {
                                    let want = input_msg["parts"][0]["mediaType"]
                                        .as_str()
                                        .or_else(|| {
                                            input_msg["parts"][0]["media_type"].as_str()
                                        })
                                        .unwrap_or("");
                                    h["parts"][0]["mediaType"].as_str().unwrap_or("") == want
                                }
                                _ => false,
                            }
                        }
                        _ => false,
                    }
                }
            }
            Expect::OkCanceled => {
                status == reqwest::StatusCode::OK
                    && v["error"].is_null()
                    && v["result"]["status"]["state"].as_str() == Some("TASK_STATE_CANCELED")
            }
            Expect::Sse | Expect::SseFirstTask => {
                // SSE 用例由 run_sse_cases 执行；run_cases 不应收到它们。
                false
            }
            Expect::Skip => true,
        };
        if !ok {
            failures.push(format!("{}: status={} body={}", c.tc, status, v));
        }
    }
    assert!(
        failures.is_empty(),
        "table case failures:\n{}",
        failures.join("\n")
    );
}

/// 创建一条 push config，返回响应 JSON。
pub async fn create_push_config(base: &str, task_id: &str, id: &str, url: &str) -> Value {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 9005,
        "method": "CreateTaskPushNotificationConfig",
        "params": {"taskId": task_id, "id": id, "url": url}
    });
    let resp = post_json(base, &body).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK, "create_push_config status");
    let v: Value = resp.json().await.expect("create_push_config json");
    assert!(
        v.get("error").is_none() && !v["result"]["id"].is_null(),
        "create_push_config: {v}"
    );
    v
}

/// 创建一个指定 contextId 的已完成任务，返回 taskId。
pub async fn create_task_with_context(base: &str, context_id: &str) -> String {
    let body = json!({
        "jsonrpc": "2.0",
        "id": 9004,
        "method": "SendMessage",
        "params": {
            "message": {
                "messageId": format!("m-ctx-{context_id}"),
                "role": "ROLE_USER",
                "contextId": context_id,
                "parts": [{"text": "hi"}]
            }
        }
    });
    let resp = post_json(base, &body).await;
    assert_eq!(resp.status(), reqwest::StatusCode::OK, "create_task_with_context status");
    let v: Value = resp.json().await.expect("json");
    v["result"]["task"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("create_task_with_context no task id: {v}"))
        .to_string()
}

/// 创建一个已取消任务，返回原 taskId。
pub async fn create_canceled_task(base: &str) -> String {
    let working = create_working_task(base).await;
    let body = json!({
        "jsonrpc": "2.0",
        "id": 9003,
        "method": "CancelTask",
        "params": {"id": working}
    });
    let resp = post_json(base, &body).await;
    assert_eq!(
        resp.status(),
        reqwest::StatusCode::OK,
        "cancel working task status"
    );
    let v: Value = resp.json().await.expect("json");
    assert_eq!(
        v["result"]["status"]["state"].as_str(),
        Some("TASK_STATE_CANCELED"),
        "cancel working task: {v}"
    );
    working
}

/// 每个用例前新建一个 Working 任务；用于 CancelTask 成功路径。
pub async fn run_cases_with_fresh_working(base: &str, cases: &[Case], base_ids: &Ids) {
    for c in cases {
        let mut ids = base_ids.clone();
        ids.working = Some(create_working_task(base).await);
        if c.body.contains("<canceled_task_id>") {
            ids.canceled = Some(create_canceled_task(base).await);
        }
        run_cases(base, std::slice::from_ref(c), &ids).await;
    }
}

/// 每个用例前新建一个 Working 任务，并读取至少一帧 SSE 后断开。
pub async fn run_sse_cases(base: &str, cases: &[Case], base_ids: &Ids) {
    let mut failures: Vec<String> = Vec::new();
    for c in cases {
        let mut ids = base_ids.clone();
        ids.working = Some(create_working_task(base).await);
        let body = resolve(c.body, &ids);
        let (status, headers, raw) = post_sse_first_frames(base, &body, 1).await;
        let content_type = headers
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let frames = parse_sse_frames(&raw);
        let mut ok = status == reqwest::StatusCode::OK
            && content_type.contains("text/event-stream")
            && !frames.is_empty();
        if matches!(c.expect, Expect::SseFirstTask) {
            ok = ok && frames.first().is_some_and(|f| f["result"]["task"].is_object());
        }
        if !ok {
            failures.push(format!(
                "{}: status={} content-type={} raw={}",
                c.tc, status, content_type, raw
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "sse case failures:\n{}",
        failures.join("\n")
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PushServerKind {
    Echo,
    Push,
}

pub struct PushCase {
    pub tc: &'static str,
    pub body: &'static str,
    pub expect: Expect,
    pub server: PushServerKind,
    pub seed: bool,
}

/// 每个推送用例起独立 server；Get/List/Delete 用例先 seed task-1/cfg-1、cfg-2。
pub async fn run_push_cases(cases: &[PushCase]) {
    for c in cases {
        let server = match c.server {
            PushServerKind::Echo => TestServer::start().await,
            PushServerKind::Push => TestServer::start_push().await,
        };
        let base = server.base.clone();
        if c.seed {
            for task in ["task-1", "t-1"] {
                let _ = create_push_config(&base, task, "cfg-1", "https://example.com/hook").await;
                let _ = create_push_config(&base, task, "cfg-2", "https://example.com/hook2").await;
            }
        }
        let case = Case {
            tc: c.tc,
            body: c.body,
            expect: c.expect,
        };
        let ids = Ids {
            known: Some("task-1".to_string()),
            ..Default::default()
        };
        run_cases(&base, std::slice::from_ref(&case), &ids).await;
    }
}
