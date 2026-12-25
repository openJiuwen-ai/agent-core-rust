//! 按会话代保存远端版本和并发组，旧代回调只能更新旧代状态。
use super::{a2a_task_stream::A2aTaskStream, *};
use uuid::Uuid;
type Resolver = dyn Fn(&Execution) -> RpcResult<A2aRoute> + Send + Sync;
type Release = dyn Fn(&str) + Send + Sync;

/// 委派目标。address 是完整 RPC 端点，instances 非空时从实例中选择并固定。
#[derive(Clone)]
pub struct A2aRoute {
    pub remote: String,
    pub address: Url,
    pub headers: Attributes,
    pub session: Value,
    pub query: String,
    /// 附加字段禁止覆盖 session、callId、remainingMs 和 minRevision。
    pub metadata: Value,
    /// 仅观察原始流，读取恢复快照不重复通知。
    pub observer: Option<Observer>,
    pub instances: Vec<Url>,
}

impl A2aRoute {
    /// 默认使用单一端点以及空的附加首部和元数据。
    pub fn new(
        remote: impl Into<String>,
        address: Url,
        session: Value,
        query: impl Into<String>,
    ) -> Self {
        Self {
            remote: remote.into(),
            address,
            headers: Attributes::new(),
            session,
            query: query.into(),
            metadata: json!({}),
            observer: None,
            instances: Vec::new(),
        }
    }
    fn validate(&self) -> RpcResult<()> {
        if !self.session.is_object()
            || !self.metadata.is_object()
            || ["session", "callId", "remainingMs", "minRevision"]
                .iter()
                .any(|k| self.metadata.get(k).is_some())
        {
            return Err(RpcFailure::invalid_input(
                "reserved or invalid A2A metadata",
            ));
        }
        validate_endpoint(&self.address, false)?;
        for uri in &self.instances {
            validate_endpoint(uri, self.address.scheme() == "https")?;
        }
        Ok(())
    }
    fn candidate(&self) -> Url {
        if self.instances.is_empty() {
            return self.address.clone();
        }
        let index = (Uuid::new_v4().as_u128() % self.instances.len() as u128) as usize;
        self.instances[index].clone()
    }
    fn message(&self, execution: &Execution, remaining: Duration, confirmed: u64) -> Value {
        let mut session = self.session.clone();
        session["sessionId"] = json!(execution.scope.session_id);
        session["deviceId"] = json!(execution.scope.device_id);
        if text(&session, "messageId").trim().is_empty() {
            session["messageId"] = json!(execution.operation_key);
        }
        let mut metadata = self.metadata.clone();
        metadata["session"] = session;
        metadata["remainingMs"] = json!(remaining.as_millis().clamp(1, i64::MAX as u128) as i64);
        metadata["callId"] = json!(execution.call.call_id);
        metadata["minRevision"] = json!(confirmed);
        json!({"message":{"role":"ROLE_USER","contextId":execution.scope.session_id,
            "messageId":execution.operation_key,"parts":[{"text":self.query}],"metadata":metadata}})
    }
}

fn validate_endpoint(address: &Url, secure: bool) -> RpcResult<()> {
    if !address.has_host()
        || !address.username().is_empty()
        || address.password().is_some()
        || address.query().is_some()
        || address.fragment().is_some()
        || !(address.scheme() == "https" || !secure && address.scheme() == "http")
    {
        return Err(RpcFailure::invalid_input("invalid A2A instance address"));
    }
    Ok(())
}

struct Pin {
    address: Url,
    link: String,
    users: usize,
}

#[derive(Default)]
struct Generation {
    confirmed: Mutex<HashMap<String, u64>>,
    pins: Mutex<HashMap<String, Pin>>,
}
impl Generation {
    fn acquire(
        self: &Arc<Self>,
        route: &A2aRoute,
        attempt: &ProtocolAttempt,
        release: Arc<Release>,
    ) -> (Url, String) {
        let remote = route.remote.clone();
        let mut pins = lock(&self.pins);
        let pin = pins.entry(remote.clone()).or_insert_with(|| Pin {
            address: route.candidate(),
            link: Uuid::new_v4().to_string(),
            users: 0,
        });
        pin.users += 1;
        let target = (pin.address.clone(), pin.link.clone());
        drop(pins);
        let generation = self.clone();
        attempt.after_io(move || {
            let mut pins = lock(&generation.pins);
            let Some(pin) = pins.get_mut(&remote) else {
                return;
            };
            pin.users -= 1;
            if pin.users != 0 {
                return;
            }
            let group = pin.link.clone();
            pins.remove(&remote);
            drop(pins);
            release(&group);
        });
        target
    }
}

/// 将会话工具调用转换为一次 A2A 流式委派。任务查询、取消和原始发送共享同一实例。
pub struct A2aCallAdapter {
    generations: Mutex<HashMap<Scope, Arc<Generation>>>,
    policies: HashMap<String, Policy>,
    resolver: Arc<Resolver>,
    transport: Arc<dyn RpcTransport>,
    observer: Option<RpcObserver>,
    release_group: Arc<Release>,
}
impl A2aCallAdapter {
    /// 观察工具调用及控制 RPC 的 request、sent、received 阶段，供宿主关联会话诊断。
    /// 事件包含调用标识、方法和剩余时长，不含请求凭证、参数或结果正文。回调应快速返回。
    pub fn with_rpc_observer(
        mut self,
        observe: impl Fn(&str, &Value) + Send + Sync + 'static,
    ) -> Self {
        self.observer = Some(Arc::new(observe));
        self
    }

    /// 绑定目录、路由解析器和唯一传输。
    pub fn new(
        policies: HashMap<String, Policy>,
        resolver: impl Fn(&Execution) -> RpcResult<A2aRoute> + Send + Sync + 'static,
        transport: Arc<dyn RpcTransport>,
    ) -> Self {
        Self {
            generations: Mutex::default(),
            policies,
            resolver: Arc::new(resolver),
            transport,
            observer: None,
            release_group: Arc::new(|_| {}),
        }
    }
    /// 注册并发组释放回调。最后一个业务和控制请求结束后触发。
    pub fn with_group_release(mut self, release: impl Fn(&str) + Send + Sync + 'static) -> Self {
        self.release_group = Arc::new(release);
        self
    }
    /// 释放当前代。仍在途的请求可以完成，后续同名会话不会继承旧实例或版本。
    pub fn release(&self, scope: &Scope) {
        lock(&self.generations).remove(scope);
    }
    /// 规范化服务地址。已以 /jsonrpc 结尾的地址保留原路径。
    ///
    /// # Errors
    /// 拒绝含凭证、查询、片段或非 HTTP(S) 的地址。
    pub fn rpc(value: &str) -> RpcResult<Url> {
        let base = value.trim_end_matches('/');
        let mut url = Url::parse(base)
            .map_err(|_| RpcFailure::invalid_input("invalid A2A service address"))?;
        validate_endpoint(&url, false)?;
        if !url.path().ends_with("/jsonrpc") {
            url.set_path(&format!("{}/a2a/jsonrpc", url.path().trim_end_matches('/')));
        }
        Ok(url)
    }
    /// 在保持首次出现顺序的同时去重。HTTPS 服务的候选实例也必须使用 HTTPS。
    ///
    /// # Errors
    /// 一项无效就拒绝整个列表，不保留部分候选。
    pub fn instances(addresses: &[String], service: Option<&Url>) -> RpcResult<Vec<Url>> {
        let secure = service.is_some_and(|v| v.scheme() == "https");
        let mut seen = HashSet::new();
        let mut instances = Vec::new();
        for value in addresses {
            let url = Self::rpc(value)?;
            validate_endpoint(&url, secure)?;
            if seen.insert(url.clone()) {
                instances.push(url);
            }
        }
        Ok(instances)
    }
}

#[async_trait]
impl Tools for A2aCallAdapter {
    async fn refresh(&self, _tenant: &str, _source: &str) -> PortResult<HashMap<String, Policy>> {
        Ok(self.policies.clone())
    }
    fn execute(&self, execution: Execution, channel: BoundCall) -> Handle {
        let resolver = self.resolver.clone();
        self.execute_with_route(execution, channel, move |request| resolver(request))
    }
}

impl A2aCallAdapter {
    /// 以单次调用持有的路由回调执行委派，沿用本适配器的连接亲和与已确认版本。
    /// 适用于每次请求独立持有回调引用、不能把它们保存在长期会话中的宿主。
    pub fn execute_with_route(
        &self,
        execution: Execution,
        channel: BoundCall,
        resolver: impl FnOnce(&Execution) -> RpcResult<A2aRoute> + Send + 'static,
    ) -> Handle {
        let generation = lock(&self.generations)
            .entry(execution.scope.clone())
            .or_default()
            .clone();
        let release = self.release_group.clone();
        ProtocolAttempt::start(
            execution,
            channel,
            self.transport.clone(),
            self.observer.clone(),
            move |attempt| async move {
                let mut route = resolver(&attempt.request)?;
                route.validate()?;
                let (address, link) = generation.acquire(&route, &attempt, release);
                let confirmed = lock(&generation.confirmed)
                    .get(&route.remote)
                    .copied()
                    .unwrap_or_default();
                let params = route.message(&attempt.request, attempt.remaining()?, confirmed);
                set_header(&mut route.headers, AFFINITY, link);
                let remote = route.remote;
                let confirm = move |revision| {
                    let mut confirmed = lock(&generation.confirmed);
                    let value = confirmed.entry(remote.clone()).or_default();
                    *value = (*value).max(revision);
                };
                A2aTaskStream::new(
                    attempt,
                    address,
                    route.headers,
                    Box::new(confirm),
                    route.observer,
                )
                .send(params)
                .await
            },
        )
    }
}
