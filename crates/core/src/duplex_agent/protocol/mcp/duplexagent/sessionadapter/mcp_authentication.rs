use super::*;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    RwLock,
};

type Renew = Arc<dyn Fn(&Attributes) -> Attributes + Send + Sync>;

type Headers = Arc<dyn Fn() -> Option<Attributes> + Send + Sync>;

/// 停止端点的动态凭证。读取与刷新都在实际发送控制请求时进行。
#[derive(Clone)]
pub struct McpControlAuth {
    headers: Headers,
    invalidate: Arc<dyn Fn() -> Option<bool> + Send + Sync>,
}

impl McpControlAuth {
    /// 为当前路由绑定获取凭证与使凭证失效的回调。控制请求只使用自己的刷新次数。
    /// 两个回调都以 None 表示宿主不可用，此时停止发送或刷新。无需鉴权可返回 Some(空映射)。
    /// invalidate 返回 Some(false) 时，只有凭证已被其他调用更新才允许重试。
    pub fn new(
        headers: impl Fn() -> Option<Attributes> + Send + Sync + 'static,
        invalidate: impl Fn() -> Option<bool> + Send + Sync + 'static,
    ) -> Self {
        Self {
            headers: Arc::new(headers),
            invalidate: Arc::new(invalidate),
        }
    }

    pub(super) fn bind(
        self,
        wire: Arc<dyn RpcTransport>,
        endpoint: Url,
        key: Option<&str>,
    ) -> Arc<dyn RpcTransport> {
        let headers = self.headers.clone();
        let renew = Arc::new(move |previous: &Attributes| {
            let Some(invalidated) = (self.invalidate)() else {
                return Attributes::new();
            };
            let Some(fresh) = (self.headers)() else {
                return Attributes::new();
            };
            if !invalidated && !token_changed(previous, &fresh) {
                return Attributes::new();
            }
            fresh
        });
        McpAuthentication::new(wire, endpoint, renew).for_control(headers, key)
    }
}

fn token_changed(previous: &Attributes, fresh: &Attributes) -> bool {
    header(fresh, "Authorization").is_some_and(|token| {
        !token.trim().is_empty() && Some(token) != header(previous, "Authorization")
    })
}

fn changed(previous: &Attributes, fresh: &Attributes) -> bool {
    if header(previous, "Authorization").is_some() {
        return token_changed(previous, fresh);
    }
    fresh
        .iter()
        .any(|(k, v)| header(previous, k) != Some(v.as_str()))
}

fn filtered(mut headers: Attributes) -> Attributes {
    headers.retain(|name, _| {
        !matches!(
            name.to_ascii_lowercase().as_str(),
            "mcp-session-id"
                | "mcp-protocol-version"
                | "idempotency-key"
                | "x-mcp-tenant-key"
                | "host"
                | "content-length"
        )
    });
    headers
}

struct Control {
    headers: Headers,
    stop_key: Option<String>,
    started: AtomicBool,
}

enum Recovery {
    None,
    RefreshOnly,
    Retry,
}

pub(super) struct McpAuthentication {
    wire: Arc<dyn RpcTransport>,
    endpoint: Url,
    renew: Renew,
    attempted: AtomicBool,
    rejected: AtomicBool,
    credentials: Arc<RwLock<Attributes>>,
    control: Option<Control>,
}

impl McpAuthentication {
    pub(super) fn new(wire: Arc<dyn RpcTransport>, endpoint: Url, renew: Renew) -> Self {
        Self {
            wire,
            endpoint,
            renew,
            attempted: AtomicBool::new(false),
            rejected: AtomicBool::new(false),
            credentials: Arc::default(),
            control: None,
        }
    }
    fn for_control(mut self, headers: Headers, key: Option<&str>) -> Arc<dyn RpcTransport> {
        self.control = Some(Control {
            headers,
            stop_key: key.map(str::to_owned),
            started: AtomicBool::new(false),
        });
        Arc::new(self)
    }

    fn recovery(&self, req: &RpcRequest) -> Recovery {
        if let Some(control) = &self.control {
            let allowed = match (req.method.as_str(), control.stop_key.as_deref()) {
                ("tasks/cancel", None) | ("initialize" | "notifications/initialized", Some(_)) => {
                    true
                }
                ("tools/call", Some(key)) => header(&req.headers, "Idempotency-Key") == Some(key),
                _ => false,
            };
            return if allowed {
                Recovery::Retry
            } else {
                Recovery::None
            };
        }
        match req.method.as_str() {
            "tools/call" => Recovery::RefreshOnly,
            "initialize" | "tools/list" | "tools/version" | "tasks/get" | "tasks/result" => {
                Recovery::Retry
            }
            _ => Recovery::None,
        }
    }

    fn version_probe(&self, request: &RpcRequest) -> bool {
        request.kind == RpcKind::Get
            && request.method == "tools/version"
            && request.address.origin() == self.endpoint.origin()
            && request.address.path()
                == format!(
                    "{}/tools/version",
                    self.endpoint.path().trim_end_matches('/')
                )
    }
    fn authorize(&self, request: &mut RpcRequest) {
        for (name, value) in self
            .credentials
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
        {
            set_header(&mut request.headers, name, value);
        }
    }
}

#[async_trait]
impl RpcTransport for McpAuthentication {
    fn mcp_control(
        &self,
        endpoint: &Url,
        key: Option<&str>,
        auth: Option<&McpControlAuth>,
    ) -> Option<Arc<dyn RpcTransport>> {
        if let Some(auth) = auth {
            return Some(auth.clone().bind(self.wire.clone(), endpoint.clone(), key));
        }
        if endpoint != &self.endpoint {
            return Some(self.wire.clone());
        }
        let credentials = self.credentials.clone();
        let headers = Arc::new(move || {
            Some(
                credentials
                    .read()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone(),
            )
        });
        Some(
            Self::new(self.wire.clone(), endpoint.clone(), self.renew.clone())
                .for_control(headers, key),
        )
    }

    fn requires_physical_completion(&self) -> bool {
        self.wire.requires_physical_completion()
    }
    fn renewed_rejection(&self) -> bool {
        self.rejected.load(Ordering::Acquire)
    }
    fn authenticated(&self) -> bool {
        true
    }

    async fn exchange(
        &self,
        mut req: RpcRequest,
        frames: &mut RpcFrames<'_>,
    ) -> RpcResult<Option<String>> {
        if req.address != self.endpoint && !self.version_probe(&req) {
            return self.wire.exchange(req, frames).await;
        }
        let until = Instant::now()
            .checked_add(req.remaining)
            .ok_or_else(|| RpcFailure::invalid_input("MCP timeout out of range"))?;
        if let Some(control) = &self.control {
            if !control.started.swap(true, Ordering::AcqRel) {
                // 获取失败时不可回退到路由中可能已经过期的凭证。
                let initial = catch_unwind(AssertUnwindSafe(|| (control.headers)()))
                    .ok()
                    .flatten()
                    .ok_or_else(|| RpcFailure::invalid_input("control credentials unavailable"))?;
                *self.credentials.write().unwrap_or_else(|e| e.into_inner()) = filtered(initial);
                req.remaining = left(until)?;
            }
        }
        self.authorize(&mut req);
        let before = frames.received();
        let mut failure = match self.wire.exchange(req.clone(), frames).await {
            Ok(header) => return Ok(header),
            Err(failure) => failure,
        };
        let action = self.recovery(&req);
        if failure.http_status != 401
            || before != frames.received()
            || matches!(action, Recovery::None)
            || self.attempted.swap(true, Ordering::AcqRel)
        {
            return Err(failure);
        }
        let Ok(headers) = catch_unwind(AssertUnwindSafe(|| (self.renew)(&req.headers))) else {
            return Err(failure);
        };
        let fresh = filtered(headers);
        if fresh.is_empty()
            || Instant::now() >= until
            || (self.control.is_some() && !changed(&req.headers, &fresh))
        {
            return Err(failure);
        }
        *self.credentials.write().unwrap_or_else(|e| e.into_inner()) = fresh;
        // 业务请求交回会话的重试裁决，只在传输层重新读取无副作用的查询。
        if matches!(action, Recovery::RefreshOnly) {
            self.rejected.store(true, Ordering::Release);
            failure.retryable = true;
            return Err(failure);
        }
        req.remaining = left(until)?;
        self.authorize(&mut req);
        self.wire.exchange(req, frames).await
    }
}
