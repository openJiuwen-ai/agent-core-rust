//! 工具目录版本探测。禁止携带租户认证头跟随重定向。
use super::mcp_dynamic_auth_headers;
use crate::common::exception::{build_error, BaseError, StatusCode};
use std::collections::HashMap;
use std::time::Duration;
use url::Url;

pub(super) fn endpoint(path: &str, query: &HashMap<String, String>) -> Option<Url> {
    let mut url = Url::parse(path).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    url.set_query(None);
    url.set_fragment(None);
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .push("tools")
        .push("version");
    if !query.is_empty() {
        url = Url::parse(&McpServerVersionCheck::append_query_params(
            url.as_str(),
            query,
        ))
        .ok()?;
    }
    Some(url)
}

/// 按服务路径探测目录版本。仅附加显式传入的查询参数和认证头，三秒内未成功则返回空。
pub async fn probe_mcp_version(
    path: &str,
    query: &HashMap<String, String>,
    headers: &HashMap<String, String>,
) -> Option<String> {
    let url = endpoint(path, query)?;
    fetch(url, headers, Duration::from_secs(3)).await.ok()
}

fn probe_error(reason: impl Into<String>) -> BaseError {
    build_error(StatusCode::ToolMcpExecutionError, reason.into())
}

async fn fetch(
    url: Url,
    headers: &HashMap<String, String>,
    timeout: Duration,
) -> Result<String, BaseError> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(timeout)
        .build()
        .map_err(|_| probe_error("version probe client initialization failed"))?;
    let mut request = client.get(url);
    let nonempty = headers
        .iter()
        .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for (name, value) in mcp_dynamic_auth_headers::parse(&nonempty)? {
        request = request.header(name, value);
    }
    let mut response = request.send().await.map_err(|error| {
        probe_error(if error.is_timeout() {
            "version probe timed out"
        } else {
            "version probe connection failed"
        })
    })?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(probe_error(format!("HTTP {}", response.status().as_u16())));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| probe_error("version response interrupted"))?
    {
        if body.len() + chunk.len() > 65_536 {
            return Err(probe_error("version response exceeds 64 KiB"));
        }
        body.extend_from_slice(&chunk);
    }
    let body =
        std::str::from_utf8(&body).map_err(|_| probe_error("invalid UTF-8 in version response"))?;
    if body.trim().is_empty() {
        return Err(probe_error("empty response body"));
    }
    let data = super::super::codec::mcp_object_type_reference::decode(body)
        .map_err(|_| probe_error("invalid JSON in version response"))?;
    match &data["tools_version"] {
        serde_json::Value::String(value) if !value.trim().is_empty() => Ok(value.clone()),
        v if v.is_number() || v.is_boolean() => Ok(v.to_string()),
        _ => Err(probe_error("no tools_version in response")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoint_drops_transport_query_and_encodes_catalog() {
        let query = HashMap::from([("tenant".into(), "a&b /".into())]);
        let url = endpoint("https://service.invalid/mcp/sub/?token=private#x", &query).unwrap();
        assert_eq!(url.path(), "/mcp/sub/tools/version");
        assert_eq!(url.query_pairs().count(), 1);
        assert_eq!(url.query_pairs().next().unwrap().1, "a&b /");
        assert!(endpoint("file:///etc", &query).is_none());
    }
}
use crate::tools::McpServerConfig;
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicI64, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};
type Fields = HashMap<String, String>;
/// 每次探测前获取当前认证头或查询参数的线程安全回调。
pub type ProbeSupplier = Arc<dyn Fn() -> Fields + Send + Sync>;
type Refresh = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Default)]
struct Server {
    endpoint: Option<String>,
    version: Option<String>,
    last_probe: Option<Instant>,
    failure: Option<(String, String)>,
    headers: Option<ProbeSupplier>,
    adopted: Option<(String, Fields)>,
    query: Option<ProbeSupplier>,
    gate: Arc<tokio::sync::Mutex<()>>,
}

/// A host owns one catalog. Its callback marks the affected server for refresh.
/// The same ID may safely be registered in an unrelated host.
pub struct McpServerVersionCheck {
    servers: Mutex<HashMap<String, Server>>,
    interval_ms: AtomicI64,
    refresh: Refresh,
}
impl McpServerVersionCheck {
    /// 创建独立的目录检查器。版本变更时在锁外调用刷新回调，默认每次均探测。
    pub fn new(refresh: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Self {
            servers: Mutex::default(),
            interval_ms: AtomicI64::new(0),
            refresh: Arc::new(refresh),
        }
    }
    /// 设置同一服务两次批量探测的最小间隔，负值按零处理。
    pub fn configure_probe_interval_ms(&self, interval_ms: i64) {
        self.interval_ms
            .store(interval_ms.max(0), Ordering::Release)
    }
    /// 返回当前最小间隔的毫秒数。
    pub fn probe_interval_ms(&self) -> i64 {
        self.interval_ms.load(Ordering::Acquire)
    }
    /// 从 HTTP(S) 服务地址派生版本地址，剔除查询串和片段。无效地址返回空。
    pub fn version_endpoint(server_path: &str) -> Option<String> {
        endpoint(server_path, &Fields::new()).map(String::from)
    }
    /// 从服务路径派生并注册版本地址，无效地址不改变已有注册。
    pub fn register_from_server_path(&self, server_id: &str, server_path: &str) {
        if let Some(url) = Self::version_endpoint(server_path) {
            self.register(server_id, &url)
        }
    }
    /// 按服务 ID 记录版本地址。重复注册同一地址保留认证配置和探测进度。
    pub fn register(&self, server_id: &str, version_endpoint: &str) {
        if server_id.trim().is_empty() || version_endpoint.trim().is_empty() {
            return;
        }
        let mut servers = self.servers.lock().unwrap();
        let server = servers.entry(server_id.into()).or_default();
        if server.endpoint.as_deref() == Some(version_endpoint) {
            return;
        }
        if server
            .adopted
            .as_ref()
            .is_some_and(|(origin, _)| origin != version_endpoint)
        {
            server.adopted = None;
        }
        server.endpoint = Some(version_endpoint.into());
        server.last_probe = None;
        // Invalidate pending IO, even if the path later changes back to its original value.
        server.gate = Arc::default();
    }
    /// 释放服务的版本、凭据和限流记录，同时丢弃该服务尚未返回的探测结果。
    pub fn unregister(&self, server_id: &str) {
        let previous = self.servers.lock().unwrap().remove(server_id);
        drop(previous);
    }
    /// 设置专用认证头回调。显式设置优先于传输认证头，传入空值可解除覆盖。
    pub fn register_probe_headers(&self, server_id: &str, header_supplier: Option<ProbeSupplier>) {
        if server_id.trim().is_empty() {
            return;
        }
        let old = {
            let mut servers = self.servers.lock().unwrap();
            let server = servers.entry(server_id.into()).or_default();
            server.adopted = None;
            std::mem::replace(&mut server.headers, header_supplier)
        };
        drop(old)
    }
    /// 设置探测专用的查询参数回调，传入空值取消。不会自动复制服务的查询凭据。
    pub fn register_probe_query_params(
        &self,
        server_id: &str,
        query_supplier: Option<ProbeSupplier>,
    ) {
        if server_id.trim().is_empty() {
            return;
        }
        let old = std::mem::replace(
            &mut self
                .servers
                .lock()
                .unwrap()
                .entry(server_id.into())
                .or_default()
                .query,
            query_supplier,
        );
        drop(old)
    }
    /// 仅在探测地址与服务匹配且没有显式覆盖时继承当前连接认证头。
    pub fn adopt_transport_headers(&self, config: &McpServerConfig) {
        if config.server_id.trim().is_empty() {
            return;
        }
        let mut servers = self.servers.lock().unwrap();
        let server = servers.entry(config.server_id.clone()).or_default();
        if server.headers.is_some() {
            return;
        }
        let Some(origin) = Self::version_endpoint(&config.server_path) else {
            return;
        };
        if server.endpoint.as_ref().is_some_and(|url| url != &origin) {
            return;
        }
        server.adopted =
            (!config.auth_headers.is_empty()).then(|| (origin, config.auth_headers.clone()));
    }
    /// 返回最近一次成功探测的版本。失败时沿用上一次结果。
    pub fn last_known_version(&self, server_id: &str) -> Option<String> {
        self.servers.lock().unwrap().get(server_id)?.version.clone()
    }
    /// 查询服务是否已登记可用的探测地址。
    pub fn check_registered(&self, server_id: &str) -> bool {
        self.servers
            .lock()
            .unwrap()
            .get(server_id)
            .is_some_and(|s| s.endpoint.is_some())
    }
    /// 强制检查一个服务，绕过最小间隔。首次发现版本或发生变化时触发刷新。
    pub async fn check_one(&self, server_id: &str) {
        self.check_one_forced(server_id).await
    }
    async fn check_one_forced(&self, server_id: &str) {
        self.probe_and_apply(server_id, false, true, Self::read_remote)
            .await;
    }
    /// 对服务 ID 去重并按间隔检查。首次成功仅记录版本，后续版本变化才触发刷新。
    pub async fn check_servers(&self, server_ids: &[String]) {
        self.check_servers_rate_limited(server_ids).await;
    }
    async fn check_servers_rate_limited(&self, server_ids: &[String]) {
        let mut seen = HashSet::new();
        for server_id in server_ids {
            if seen.insert(server_id) {
                self.check_server_rate_limited(server_id, true).await
            }
        }
    }
    /// 按间隔检查全部已注册服务，首次发现版本或发生变化时触发刷新。
    pub async fn check_all(&self) {
        self.check_all_rate_limited().await
    }
    async fn check_all_rate_limited(&self) {
        let ids: Vec<_> = self.servers.lock().unwrap().keys().cloned().collect();
        for id in ids {
            self.check_server_rate_limited(&id, false).await
        }
    }
    async fn check_server_rate_limited(&self, server_id: &str, seed_if_first_seen: bool) {
        self.probe_and_apply(server_id, seed_if_first_seen, false, Self::read_remote)
            .await;
    }
    fn recently_probed(&self, server: &Server) -> bool {
        server
            .last_probe
            .is_some_and(|t| t.elapsed() < Duration::from_millis(self.probe_interval_ms() as u64))
    }
    fn headers_for(headers: Option<ProbeSupplier>, adopted: Option<Fields>) -> Fields {
        match headers {
            Some(get) => {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| get())).unwrap_or_default()
            }
            None => adopted.unwrap_or_default(),
        }
    }
    fn query_params_for(query: Option<ProbeSupplier>) -> Option<Fields> {
        match query {
            Some(get) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| get())).ok(),
            None => Some(Fields::new()),
        }
    }
    async fn read_remote(url: String, headers: Fields, query: Fields) -> Result<String, BaseError> {
        Self::fetch_version(&url, &headers, &query).await
    }
    /// 直接访问版本端点。请求限时五秒，不跟随重定向，响应上限为 64 KiB。
    ///
    /// # Errors
    /// 地址、请求头、响应状态或内容无效以及请求超时均返回错误。错误不包含响应正文或 URL 查询参数。
    pub async fn fetch_version(
        endpoint: &str,
        headers: &Fields,
        query_params: &Fields,
    ) -> Result<String, BaseError> {
        let url = Url::parse(&Self::append_query_params(endpoint, query_params))
            .map_err(|_| probe_error("invalid version endpoint"))?;
        if !matches!(url.scheme(), "https" | "http")
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(probe_error(
                "version endpoint must be HTTP(S) without user information",
            ));
        }
        fetch(url, headers, Duration::from_secs(5)).await
    }

    async fn probe_and_apply<F: std::future::Future<Output = Result<String, BaseError>>>(
        &self,
        server_id: &str,
        seed_if_first_seen: bool,
        force: bool,
        read: impl FnOnce(String, Fields, Fields) -> F,
    ) {
        let Some(gate) = self
            .servers
            .lock()
            .unwrap()
            .get(server_id)
            .map(|s| s.gate.clone())
        else {
            return;
        };
        let guard = gate.lock().await;
        let (url, headers, adopted, query) = {
            let servers = self.servers.lock().unwrap();
            let Some(s) = servers.get(server_id) else {
                return;
            };
            if !Arc::ptr_eq(&gate, &s.gate) || (!force && self.recently_probed(s)) {
                return;
            }
            let Some(url) = s.endpoint.clone() else {
                return;
            };
            (
                url,
                s.headers.clone(),
                s.adopted.as_ref().map(|(_, h)| h.clone()),
                s.query.clone(),
            )
        };
        let result = match Self::query_params_for(query) {
            Some(query) => read(url.clone(), Self::headers_for(headers, adopted), query).await,
            None => Err(probe_error("probe query provider failed")),
        };
        let changed = {
            let mut servers = self.servers.lock().unwrap();
            let Some(server) = servers
                .get_mut(server_id)
                .filter(|s| Arc::ptr_eq(&gate, &s.gate))
            else {
                return;
            };
            server.last_probe = Some(Instant::now());
            let next = match result {
                Ok(next) => next,
                Err(err) => {
                    let report = Self::should_report_failure(server, &url, err.message());
                    drop(servers);
                    drop(guard);
                    if report {
                        log::warn!(
                            "MCP version probe failed for {server_id}: {}",
                            err.message()
                        );
                    }
                    return;
                }
            };
            Self::clear_failure(server);
            let old = server.version.replace(next.clone());
            old.map_or(!seed_if_first_seen, |old| old != next)
        };
        drop(guard);
        if changed {
            (self.refresh)(server_id)
        }
    }
    fn should_report_failure(server: &mut Server, endpoint: &str, reason: &str) -> bool {
        let signature = (endpoint.to_owned(), reason.to_owned());
        if server.failure.as_ref() == Some(&signature) {
            return false;
        }
        server.failure = Some(signature);
        true
    }
    fn clear_failure(server: &mut Server) -> bool {
        server.failure.take().is_some()
    }
    fn encode_query_component(value: &str) -> String {
        url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
    }
    /// 将名称和值均非空白的查询参数编码后追加到 URL，保留已有查询和片段。
    pub fn append_query_params(endpoint: &str, query_params: &Fields) -> String {
        let query = query_params
            .iter()
            .filter(|(k, v)| !k.trim().is_empty() && !v.trim().is_empty())
            .map(|(k, v)| {
                format!(
                    "{}={}",
                    Self::encode_query_component(k),
                    Self::encode_query_component(v)
                )
            })
            .collect::<Vec<_>>()
            .join("&");
        if query.is_empty() {
            return endpoint.to_owned();
        }
        let (base, fragment) = endpoint.split_at(endpoint.find('#').unwrap_or(endpoint.len()));
        let sep = if base.ends_with(['?', '&']) {
            ""
        } else if base.contains('?') {
            "&"
        } else {
            "?"
        };
        format!("{base}{sep}{query}{fragment}")
    }
}

#[cfg(test)]
mod version_contracts {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    #[test]
    fn version_query_keeps_existing_query_and_fragment() {
        let q = Fields::from([
            ("a &".into(), "x+y/".into()),
            ("ignored".into(), " ".into()),
        ]);
        assert_eq!(
            McpServerVersionCheck::append_query_params("https://host/v?x=y#f", &q),
            "https://host/v?x=y&a+%26=x%2By%2F#f"
        );
    }
    #[test]
    fn suppress_only_repeated_failures_for_the_same_endpoint_and_reason() {
        let mut server = Server::default();
        let report = McpServerVersionCheck::should_report_failure;
        assert!(report(&mut server, "a", "HTTP 404"));
        assert!(!report(&mut server, "a", "HTTP 404"));
        assert!(report(&mut server, "a", "HTTP 500"));
        assert!(report(&mut server, "b", "HTTP 500"));
        assert!(McpServerVersionCheck::clear_failure(&mut server));
        assert!(!McpServerVersionCheck::clear_failure(&mut server));
        assert!(report(&mut server, "b", "HTTP 500"));
    }

    #[tokio::test]
    async fn seed_rate_limit_failure_and_replacement() {
        let calls = Arc::new(AtomicUsize::new(0));
        let refreshed = calls.clone();
        let check = McpServerVersionCheck::new(move |id| {
            assert_eq!(id, "s");
            refreshed.fetch_add(1, Ordering::Relaxed);
        });
        check.register_from_server_path("s", "https://s.invalid/mcp");
        check.configure_probe_interval_ms(60000);
        check
            .probe_and_apply("s", true, false, |url, _, _| async move {
                assert_eq!(url, "https://s.invalid/mcp/tools/version");
                Ok("1".into())
            })
            .await;
        check
            .probe_and_apply("s", false, false, |_, _, _| async {
                panic!("not rate limited")
            })
            .await;
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        check
            .probe_and_apply("s", false, true, |_, _, _| async {
                Err(probe_error("unavailable"))
            })
            .await;
        assert_eq!(check.last_known_version("s").as_deref(), Some("1"));
        check
            .probe_and_apply("s", false, true, |_, _, _| async { Ok("2".into()) })
            .await;
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        check
            .probe_and_apply("s", false, true, |_, _, _| async {
                check.unregister("s");
                check.register_from_server_path("s", "https://other.invalid/mcp");
                Ok("stale".into())
            })
            .await;
        assert_eq!(check.last_known_version("s"), None);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
}
