//! 双工工具端口只转换目录、路由和执行身份，普通与双工调用共享 RemoteAgent。
use super::*;
type Resolver = dyn Fn(&Execution) -> RpcResult<A2aRoute> + Send + Sync;
/// 将会话工具调用转换为一次 A2A 流式委派。任务查询、取消和原始发送共享同一实例。
pub struct A2aCallAdapter {
    policies: HashMap<String, Policy>,
    resolver: Arc<Resolver>,
    remote: RemoteAgent,
}
impl A2aCallAdapter {
    /// 观察工具调用及控制 RPC 的 request、sent、received 阶段，供宿主关联会话诊断。
    /// 事件包含调用标识、方法和剩余时长，不含请求凭证、参数或结果正文。回调应快速返回。
    pub fn with_rpc_observer(
        mut self,
        observe: impl Fn(&str, &Value) + Send + Sync + 'static,
    ) -> Self {
        self.remote = self.remote.with_rpc_observer(observe);
        self
    }

    /// 绑定目录、路由解析器和唯一传输。
    pub fn new(
        policies: HashMap<String, Policy>,
        resolver: impl Fn(&Execution) -> RpcResult<A2aRoute> + Send + Sync + 'static,
        transport: Arc<dyn RpcTransport>,
    ) -> Self {
        Self::with_remote_agent(policies, resolver, RemoteAgent::new(transport))
    }
    /// 共用已有的远程代理，包括同一 Scope 下的实例亲和与已确认版本。
    pub fn with_remote_agent(
        policies: HashMap<String, Policy>,
        resolver: impl Fn(&Execution) -> RpcResult<A2aRoute> + Send + Sync + 'static,
        remote: RemoteAgent,
    ) -> Self {
        Self {
            policies,
            resolver: Arc::new(resolver),
            remote,
        }
    }
    /// 注册并发组释放回调。最后一个业务和控制请求结束后触发。
    pub fn with_group_release(mut self, release: impl Fn(&str) + Send + Sync + 'static) -> Self {
        self.remote = self.remote.with_group_release(release);
        self
    }
    /// 释放当前代。仍在途的请求可以完成，后续同名会话不会继承旧实例或版本。
    pub fn release(&self, scope: &Scope) {
        self.remote.release(scope);
    }
    /// 规范化服务地址。已以 /jsonrpc 结尾的地址保留原路径。
    ///
    /// # Errors
    /// 拒绝含凭证、查询、片段或非 HTTP(S) 的地址。
    pub fn rpc(value: &str) -> RpcResult<Url> {
        A2aHttp::rpc(value)
    }
    /// 在保持首次出现顺序的同时去重。HTTPS 服务的候选实例也必须使用 HTTPS。
    ///
    /// # Errors
    /// 一项无效就拒绝整个列表，不保留部分候选。
    pub fn instances(addresses: &[String], service: Option<&Url>) -> RpcResult<Vec<Url>> {
        A2aHttp::instances(addresses, service)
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
        self.execute_with_async_route(execution, channel, move |execution| async move {
            resolver(&execution)
        })
    }

    /// 调用前捕获当前会话的客户端。宿主可在独立执行器中异步解析路由，
    /// 期间无需阻塞其他任务，旧回调也不能进入同名新会话。
    ///
    /// # Panics
    /// 必须在 Tokio 运行时调用。
    pub fn execute_with_async_route<F>(
        &self,
        execution: Execution,
        channel: BoundCall,
        resolver: impl FnOnce(Execution) -> F + Send + 'static,
    ) -> Handle
    where
        F: std::future::Future<Output = RpcResult<A2aRoute>> + Send + 'static,
    {
        let call = RemoteCall::from(&execution);
        self.remote.tool(
            AttemptInfo::tool(&execution),
            call,
            async move { resolver(execution).await.map(RemoteMessage::from) },
            channel,
        )
    }
}
