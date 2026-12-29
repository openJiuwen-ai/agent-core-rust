use super::a2a_http::validate_endpoint;
use super::*;
use uuid::Uuid;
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
    pub(super) fn validate(&self) -> RpcResult<()> {
        if self.remote.trim().is_empty()
            || !self.session.is_object()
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
    pub(super) fn candidate(&self) -> Url {
        if self.instances.is_empty() {
            return self.address.clone();
        }
        let index = (Uuid::new_v4().as_u128() % self.instances.len() as u128) as usize;
        self.instances[index].clone()
    }
}

/// 一次发送所需的路由、消息和最低远端版本。路由中的地址已经规范化。
#[derive(Clone)]
pub struct RemoteMessage {
    pub route: A2aRoute,
    pub min_revision: u64,
}
impl From<A2aRoute> for RemoteMessage {
    fn from(route: A2aRoute) -> Self {
        Self {
            route,
            min_revision: 0,
        }
    }
}
impl RemoteMessage {
    /// 由服务根地址或完整 RPC 地址构造一条文本消息。
    ///
    /// # Errors
    /// 地址包含凭据、片段、查询或不支持的协议时拒绝构造。
    pub fn new(
        remote: impl Into<String>,
        service: &str,
        query: impl Into<String>,
    ) -> RpcResult<Self> {
        let route = A2aRoute::new(remote, A2aHttp::rpc(service)?, json!({}), query);
        route.validate()?;
        Ok(route.into())
    }
}
