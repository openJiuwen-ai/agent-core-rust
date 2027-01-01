//! 将订阅目录、握手、调用、任务及独立停止操作绑定到同一会话尝试。
use super::{
    mcp_authentication::McpAuthentication,
    mcp_task_poller::{unwrap_task, McpTaskPoller},
    mcp_task_read::McpTaskRead,
    *,
};
use crate::tools::mcp::task::{
    mcp_task_metadata::McpTaskMetadata, mcp_task_rpc_steps::task_ttl_ms, McpTaskSupportMode,
    DEFAULT_TASK_TTL_MS,
};
use std::collections::HashSet;

type Resolver = dyn Fn(&Execution) -> RpcResult<McpRoute> + Send + Sync;
type ControlAuthResolver = dyn Fn(&McpRoute) -> McpControlAuth + Send + Sync;
type StopDecision = dyn Fn(&Value) -> Option<bool> + Send + Sync;

/// 独立停止命令。仅当业务请求已送出，且尚无终态时才执行一次。
#[derive(Clone)]
pub struct McpStop {
    address: Url,
    headers: Attributes,
    name: String,
    args: Value,
    accepted: Arc<StopDecision>,
}
impl McpStop {
    /// 构造使用独立握手的停止命令。响应未表明是否接受时保留未知状态。
    ///
    /// # Errors
    /// 命令名称为空或参数不是对象时返回错误。
    pub fn new(
        address: Url,
        headers: Attributes,
        name: impl Into<String>,
        args: Value,
    ) -> RpcResult<Self> {
        let name = name.into();
        if name.trim().is_empty() || !args.is_object() {
            return Err(RpcFailure::invalid_input("invalid MCP stop command"));
        }
        Ok(Self {
            address,
            headers,
            name,
            args,
            accepted: Arc::new(|_| None),
        })
    }
    /// 补充设备自定义的停止确认解析器。标准 isError 和 accepted 优先。
    pub fn with_acceptance(
        mut self,
        parse: impl Fn(&Value) -> Option<bool> + Send + Sync + 'static,
    ) -> Self {
        self.accepted = Arc::new(parse);
        self
    }

    async fn run(
        self,
        attempt: Arc<ProtocolAttempt>,
        wire: Arc<dyn RpcTransport>,
        mut binding: Value,
    ) -> RpcResult<()> {
        let until = Instant::now() + Duration::from_secs(3);
        let mut headers = self.headers;
        let init = request(&self.address, &headers, "initialize", hello(), left(until)?);
        let token = attempt
            .control(&wire, init, |frame| {
                negotiate(&mut headers, &frame);
                Ok(false)
            })
            .await?;
        if let Some(t) = token {
            set_header(&mut headers, "Mcp-Session-Id", t);
        }
        let ready = request(
            &self.address,
            &headers,
            "notifications/initialized",
            json!({}),
            left(until)?,
        );
        attempt.control(&wire, ready, |_| Ok(false)).await?;
        let key = format!("{}/stop", attempt.request.operation_key);
        binding["operationKey"] = json!(key);
        set_header(&mut headers, "Idempotency-Key", key);
        let params = json!({"name":self.name,"arguments":self.args,"_meta":binding});
        let call = request(&self.address, &headers, "tools/call", params, left(until)?);
        let mut replies = Vec::new();
        attempt
            .control(&wire, call, |v| {
                replies.push(v);
                Ok(false)
            })
            .await?;
        if let [reply] = replies.as_slice() {
            let accepted = if reply["isError"] == true {
                Some(false)
            } else {
                reply["accepted"]
                    .as_bool()
                    .or_else(|| (self.accepted)(reply))
            };
            if let Some(ok) = accepted {
                attempt.control_outcome(if ok {
                    "CANCEL_ACCEPTED"
                } else {
                    "CANCEL_REJECTED"
                });
            }
        }
        Ok(())
    }
}

/// 一次调用确定的 MCP 目标、工具与请求选项。会话标识由调用端提供，握手令牌由服务器发放。
#[derive(Clone)]
pub struct McpRoute {
    pub address: Url,
    pub headers: Attributes,
    pub session: Value,
    pub name: String,
    pub task: bool,
    pub working_text: String,
    pub stop: Option<McpStop>,
    /// 仅对目录已确认无状态的首轮调用跳过握手。
    pub stateless_version: String,
    /// 附加到 _meta 的非保留字段。
    pub metadata: Value,
    pub task_ttl_ms: u64,
}
impl McpRoute {
    /// 以同步调用、空元数据、标准任务生存期和每次协商为默认选项。
    pub fn new(address: Url, name: impl Into<String>, session: Value) -> Self {
        Self {
            address,
            headers: Attributes::new(),
            session,
            name: name.into(),
            task: false,
            working_text: String::new(),
            stop: None,
            stateless_version: String::new(),
            metadata: json!({}),
            task_ttl_ms: DEFAULT_TASK_TTL_MS,
        }
    }
    fn params(&self, call: &Execution, binding: &Value) -> RpcResult<Value> {
        let Some(extra) = self.metadata.as_object() else {
            return Err(RpcFailure::invalid_input("invalid MCP metadata"));
        };
        if self.task_ttl_ms == 0
            || self.task_ttl_ms > i64::MAX as u64
            || self.name.trim().is_empty()
        {
            return Err(RpcFailure::invalid_input("invalid MCP request options"));
        }
        let args: Value = serde_json::from_str(&call.call.arguments_json)
            .map_err(|_| RpcFailure::invalid_input("invalid MCP arguments"))?;
        if !args.is_object() {
            return Err(RpcFailure::invalid_input("MCP arguments must be an object"));
        }
        let mut meta = binding.clone();
        for (key, value) in extra {
            let normalized = key.replace(['_', '-'], "").to_ascii_lowercase();
            if !matches!(
                normalized.as_str(),
                "session"
                    | "sessionid"
                    | "tenant"
                    | "tenantid"
                    | "toolcallid"
                    | "operationkey"
                    | "idempotencykey"
                    | "openjiuwen/idempotencykey"
                    | "progresstoken"
            ) {
                meta[key] = value.clone();
            }
        }
        let mut params = json!({"name":self.name,"arguments":args,"_meta":meta});
        if self.task {
            params["task"] = json!({"ttl":self.task_ttl_ms});
        }
        Ok(params)
    }
}

/// 按服务端顺序拼接的完整目录以及可复用的无状态协议版本。
pub struct McpDiscovery {
    pub tools: Vec<McpToolDescriptor>,
    pub stateless_version: String,
}

struct Bounded {
    wire: Arc<dyn RpcTransport>,
    limit: Duration,
}
#[async_trait]
impl RpcTransport for Bounded {
    fn mcp_control(
        &self,
        endpoint: &Url,
        key: Option<&str>,
        auth: Option<&McpControlAuth>,
    ) -> Option<Arc<dyn RpcTransport>> {
        self.wire
            .mcp_control(endpoint, key, auth)
            .map(|wire| McpCallAdapter::bounded(wire, self.limit))
    }
    fn requires_physical_completion(&self) -> bool {
        self.wire.requires_physical_completion()
    }
    fn renewed_rejection(&self) -> bool {
        self.wire.renewed_rejection()
    }
    fn authenticated(&self) -> bool {
        self.wire.authenticated()
    }
    async fn exchange(
        &self,
        mut request: RpcRequest,
        frames: &mut RpcFrames<'_>,
    ) -> RpcResult<Option<String>> {
        if request.method == "tools/call" {
            request.remaining = request.remaining.min(self.limit);
        }
        if self.wire.requires_physical_completion() {
            return self.wire.exchange(request, frames).await;
        }
        tokio::time::timeout(request.remaining, self.wire.exchange(request, frames))
            .await
            .map_err(|_| RpcFailure::timeout(SendEvidence::Unknown))?
    }
}

/// MCP 会话端口。解析器在每次尝试时选定路由，传输层不会自行重放业务调用。
pub struct McpCallAdapter {
    policies: HashMap<String, Policy>,
    resolver: Arc<Resolver>,
    transport: Arc<dyn RpcTransport>,
    observer: Option<RpcObserver>,
    control_auth: Option<Arc<ControlAuthResolver>>,
    status_messages: McpTaskStatusMessagePolicy,
}
impl McpCallAdapter {
    /// 观察工具调用及控制 RPC 的 request、sent、received 阶段，供宿主关联会话诊断。
    /// 事件包含调用标识、方法和剩余时长，不含请求凭证、参数或结果正文。回调应快速返回。
    pub fn with_rpc_observer(
        mut self,
        observe: impl Fn(&str, &Value) + Send + Sync + 'static,
    ) -> Self {
        self.observer = Some(Arc::new(observe));
        self
    }

    /// 为停止请求单独选取鉴权端点。回调返回惰性凭证，不覆盖任务自身的认证状态。
    pub fn with_control_auth(
        mut self,
        resolve: impl Fn(&McpRoute) -> McpControlAuth + Send + Sync + 'static,
    ) -> Self {
        self.control_auth = Some(Arc::new(resolve));
        self
    }

    /// 为当前客户端设置工作进度判定策略，不影响其他客户端。
    pub fn with_status_messages(mut self, policy: McpTaskStatusMessagePolicy) -> Self {
        self.status_messages = policy;
        self
    }

    /// 固定目录策略，并在每次尝试开始时解析实际工具名和端点。
    pub fn new(
        policies: HashMap<String, Policy>,
        resolver: impl Fn(&Execution) -> RpcResult<McpRoute> + Send + Sync + 'static,
        transport: Arc<dyn RpcTransport>,
    ) -> Self {
        Self {
            policies,
            resolver: Arc::new(resolver),
            transport,
            observer: None,
            control_auth: None,
            status_messages: McpTaskStatusMessagePolicy::default(),
        }
    }
    /// 仅为指定端点和它的版本查询刷新凭证。非幂等调用的再次执行由会话端决定。
    pub fn authenticated(
        wire: Arc<dyn RpcTransport>,
        endpoint: Url,
        renew: impl Fn(&Attributes) -> Attributes + Send + Sync + 'static,
    ) -> Arc<dyn RpcTransport> {
        Arc::new(McpAuthentication::new(wire, endpoint, Arc::new(renew)))
    }
    /// 限制单次工具调用的时长。零保留原预算，目录、协商和查询不受该上限影响。
    pub fn bounded(wire: Arc<dyn RpcTransport>, limit: Duration) -> Arc<dyn RpcTransport> {
        if limit.is_zero() {
            wire
        } else {
            Arc::new(Bounded { wire, limit })
        }
    }
    /// 根据工具声明与本地偏好确定是否启用任务。缺省声明按可选处理。
    pub fn uses_tasks(tool: &serde_json::Map<String, Value>, preference: bool) -> bool {
        match McpTaskMetadata::declared_support(tool).unwrap_or(McpTaskSupportMode::Optional) {
            McpTaskSupportMode::Required => true,
            McpTaskSupportMode::Optional => preference,
            McpTaskSupportMode::Forbidden => false,
        }
    }
    /// 解析配置中的 task_ttl_ms，缺省使用标准生存期。
    ///
    /// # Errors
    /// 必须能精确表示为有符号 64 位正整数毫秒。
    pub fn task_ttl(params: &Value) -> RpcResult<u64> {
        task_ttl_ms(params.get("task_ttl_ms"))
            .map(|ttl| ttl as u64)
            .map_err(|_| RpcFailure::invalid_input("invalid MCP task_ttl_ms"))
    }
    pub(super) async fn collect(
        &self,
        request: RpcRequest,
    ) -> RpcResult<(Option<String>, Vec<Value>)> {
        let mut replies = Vec::new();
        let mut consume = |v| {
            replies.push(v);
            Ok(false)
        };
        let mut sent = || {};
        let mut frames = RpcFrames::new(&mut sent, &mut consume);
        let token = tokio::time::timeout(
            request.remaining,
            self.transport.exchange(request, &mut frames),
        )
        .await
        .map_err(|_| RpcFailure::timeout(SendEvidence::Unknown))??;
        Ok((token, replies))
    }
    /// 在同一时间预算内完成协商和分页。仅无会话令牌的服务复用版本。
    ///
    /// # Errors
    /// 请求失败、游标重复、工具描述无效或超过预算时不返回部分目录。
    pub async fn discover(
        &self,
        address: &Url,
        headers: &Attributes,
        metadata: Value,
        remaining: Duration,
    ) -> RpcResult<McpDiscovery> {
        let until = Instant::now()
            .checked_add(remaining)
            .ok_or_else(|| RpcFailure::invalid_input("MCP timeout out of range"))?;
        let mut headers = headers.clone();
        let (token, hello) = self
            .collect(request(
                address,
                &headers,
                "initialize",
                hello(),
                left(until)?,
            ))
            .await?;
        let version = hello
            .iter()
            .find_map(|frame| negotiate(&mut headers, frame))
            .unwrap_or_default();
        let stateless_version = if let Some(token) = token {
            set_header(&mut headers, "Mcp-Session-Id", token);
            String::new()
        } else {
            version
        };
        self.collect(request(
            address,
            &headers,
            "notifications/initialized",
            json!({}),
            left(until)?,
        ))
        .await?;
        let mut cursors = HashSet::new();
        let mut tools = Vec::new();
        let mut params = json!({"_meta":metadata});
        loop {
            let (_, replies) = self
                .collect(request(
                    address,
                    &headers,
                    "tools/list",
                    params.clone(),
                    left(until)?,
                ))
                .await?;
            let page = replies
                .iter()
                .find(|v| v.get("tools").is_some())
                .ok_or_else(|| RpcFailure::invalid("missing MCP tools"))?;
            let items = page["tools"]
                .as_array()
                .ok_or_else(|| RpcFailure::invalid("invalid MCP catalog"))?;
            for item in items {
                tools.push(McpToolDescriptor::parse(item.clone())?);
            }
            let next = text(page, "nextCursor");
            if next.is_empty() {
                return Ok(McpDiscovery {
                    tools,
                    stateless_version,
                });
            }
            if !cursors.insert(next.to_owned()) {
                return Err(RpcFailure::invalid("repeated MCP cursor"));
            }
            params["cursor"] = json!(next);
        }
    }

    async fn run(
        attempt: Arc<ProtocolAttempt>,
        call: &Execution,
        mut route: McpRoute,
        control_auth: Option<Arc<ControlAuthResolver>>,
        status_messages: McpTaskStatusMessagePolicy,
    ) -> RpcResult<()> {
        let binding = json!({"toolCallId":call.call.call_id,"operationKey":call.operation_key,"session":route.session});
        let params = route.params(call, &binding)?;
        let auth = control_auth.map(|resolve| resolve(&route));
        let endpoint = route.stop.as_ref().map_or(&route.address, |s| &s.address);
        let key = route
            .stop
            .as_ref()
            .map(|_| format!("{}/stop", call.operation_key));
        let wire = &attempt.transport;
        let control = wire
            .mcp_control(endpoint, key.as_deref(), auth.as_ref())
            .unwrap_or_else(|| match auth {
                Some(auth) => auth.bind(wire.clone(), endpoint.clone(), key.as_deref()),
                None => wire.clone(),
            });
        let mut headers = route.headers;
        if route.stateless_version.is_empty() || call.attempt > 1 {
            let init = request(
                &route.address,
                &headers,
                "initialize",
                hello(),
                attempt.remaining()?,
            );
            let token = attempt
                .rpc(init, false, |response| {
                    negotiate(&mut headers, &response);
                    Ok(false)
                })
                .await?;
            if let Some(t) = token {
                set_header(&mut headers, "Mcp-Session-Id", t);
            }
            let ready = request(
                &route.address,
                &headers,
                "notifications/initialized",
                json!({}),
                attempt.remaining()?,
            );
            attempt.rpc(ready, false, |_| Ok(false)).await?;
        } else {
            set_header(
                &mut headers,
                "MCP-Protocol-Version",
                route.stateless_version,
            );
        }
        if let Some(stop) = route.stop.take() {
            let wire = control.clone();
            attempt.bind_stop(move |a| stop.run(a, wire, binding));
        }
        let read = McpTaskRead {
            attempt: &attempt,
            address: &route.address,
            headers: &headers,
        };
        let result = read.fetch("tools/call", params).await?;
        if result.get("task").is_some()
            || result.get("taskId").is_some() && result.get("status").is_some()
        {
            let task = unwrap_task(result);
            let id = text(&task, "taskId").to_string();
            if id.is_empty() {
                return Err(RpcFailure::invalid("task has no identifier"));
            }
            let cancel = request(
                &route.address,
                &headers,
                "tasks/cancel",
                json!({"taskId":id}),
                Duration::from_secs(3),
            );
            let expected = id.clone();
            attempt.bind_task(control, cancel, move |attempt, ack| {
                let stopped = unwrap_task(ack);
                if text(&stopped, "taskId") != expected {
                    return;
                }
                match text(&stopped, "status").to_ascii_lowercase().as_str() {
                    "cancelled" | "canceled" => attempt.control_outcome("CANCEL_APPLIED"),
                    "failed" | "rejected" => attempt.control_outcome("CANCEL_REJECTED"),
                    _ => {}
                }
            });
            return McpTaskPoller {
                status_messages,
                read,
                id,
                working_text: &route.working_text,
            }
            .follow(task)
            .await;
        }
        if result.as_object().is_none_or(|o| o.is_empty())
            || result.get("taskId").is_some()
            || result.get("status").is_some()
                && ["content", "structuredContent", "isError"]
                    .iter()
                    .all(|k| result.get(k).is_none())
        {
            return Err(RpcFailure::invalid("incomplete MCP response"));
        }
        let kind = if result["isError"] == true {
            ReportKind::Failed
        } else {
            ReportKind::Completed
        };
        attempt.report(kind, result, None, true);
        Ok(())
    }
}

#[async_trait]
impl Tools for McpCallAdapter {
    async fn refresh(&self, _tenant: &str, _source: &str) -> PortResult<HashMap<String, Policy>> {
        Ok(self.policies.clone())
    }
    fn execute(&self, execution: Execution, channel: BoundCall) -> Handle {
        let wire = self.transport.clone();
        let attempt = execution.attempt;
        let channel = if wire.authenticated()
            && !self
                .policies
                .get(&execution.call.name)
                .is_some_and(|p| p.idempotent)
        {
            BoundCall::new(move |mut fact| {
                if fact.kind == ReportKind::AttemptFailed && fact.retryable {
                    fact.retryable = attempt == 1
                        && wire.renewed_rejection()
                        && fact.evidence == SendEvidence::NotExecuted;
                }
                channel.report(fact)
            })
        } else {
            channel
        };
        let control_auth = self.control_auth.clone();
        let status_messages = self.status_messages.clone();
        let resolver = self.resolver.clone();
        ProtocolAttempt::start(
            super::super::protocol_attempt::AttemptInfo::tool(&execution),
            channel,
            self.transport.clone(),
            self.observer.clone(),
            move |a| async move {
                let route = resolver(&execution)?;
                Self::run(a, &execution, route, control_auth, status_messages).await
            },
        )
    }
}

fn hello() -> Value {
    json!({"protocolVersion":"2025-11-25","capabilities":{"tasks":{"requests":{"tools":{"call":{}}}}},
        "clientInfo":{"name":"OpenJiuwen","version":"1"}})
}
fn negotiate(headers: &mut Attributes, response: &Value) -> Option<String> {
    let version = text(response, "protocolVersion");
    if version.len() != 10
        || !version.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
    {
        return None;
    }
    set_header(headers, "MCP-Protocol-Version", version);
    Some(version.into())
}
