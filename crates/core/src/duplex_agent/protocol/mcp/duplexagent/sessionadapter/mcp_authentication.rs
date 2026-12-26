use super::*;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    RwLock,
};

type Renew = Arc<dyn Fn(&Attributes) -> Attributes + Send + Sync>;

pub(super) struct McpAuthentication {
    wire: Arc<dyn RpcTransport>,
    endpoint: Url,
    renew: Renew,
    attempted: AtomicBool,
    rejected: AtomicBool,
    credentials: RwLock<Attributes>,
}

impl McpAuthentication {
    pub(super) fn new(wire: Arc<dyn RpcTransport>, endpoint: Url, renew: Renew) -> Self {
        Self {
            wire,
            endpoint,
            renew,
            attempted: AtomicBool::new(false),
            rejected: AtomicBool::new(false),
            credentials: RwLock::default(),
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
        let until = Instant::now() + req.remaining;
        self.authorize(&mut req);
        let before = frames.received();
        let mut failure = match self.wire.exchange(req.clone(), frames).await {
            Ok(header) => return Ok(header),
            Err(failure) => failure,
        };
        let business = req.method == "tools/call"
            && !header(&req.headers, "Idempotency-Key").is_some_and(|k| k.ends_with("/stop"));
        let read = matches!(
            req.method.as_str(),
            "initialize" | "tools/list" | "tools/version" | "tasks/get" | "tasks/result"
        );
        if failure.http_status != 401
            || before != frames.received()
            || !(business || read)
            || self.attempted.swap(true, Ordering::AcqRel)
        {
            return Err(failure);
        }
        let Ok(mut fresh) = catch_unwind(AssertUnwindSafe(|| (self.renew)(&req.headers))) else {
            return Err(failure);
        };
        fresh.retain(|name, _| {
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
        if fresh.is_empty() || Instant::now() >= until {
            return Err(failure);
        }
        *self.credentials.write().unwrap_or_else(|e| e.into_inner()) = fresh;
        // 业务请求交回会话的重试裁决，只在传输层重新读取无副作用的查询。
        if business {
            self.rejected.store(true, Ordering::Release);
            failure.retryable = true;
            return Err(failure);
        }
        req.remaining = left(until)?;
        self.authorize(&mut req);
        self.wire.exchange(req, frames).await
    }
}
