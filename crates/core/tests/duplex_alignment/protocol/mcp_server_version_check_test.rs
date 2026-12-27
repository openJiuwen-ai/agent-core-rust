use super::*;
use openjiuwen_core::tools::{McpServerVersionCheck as Versions, ProbeSupplier};
use tokio::{io::AsyncWriteExt, net::TcpListener};

struct Catalog {
    path: String,
    requests: Arc<Mutex<Vec<String>>>,
    version: Arc<AtomicUsize>,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Catalog {
    fn drop(&mut self) {
        self.server.abort();
    }
}

impl Catalog {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let path = format!(
            "http://{}/mcp/car/?key=transport-only#ignore",
            listener.local_addr().unwrap()
        );
        let requests = Arc::new(Mutex::new(Vec::new()));
        let version = Arc::new(AtomicUsize::new(1));
        let seen = requests.clone();
        let current = version.clone();
        let server = tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let Some((head, _)) = read_http_request(&mut socket).await else {
                    continue;
                };
                seen.lock().unwrap().push(head);
                let n = current.load(Ordering::SeqCst);
                let (status, body) = match n {
                    400 => ("400 Bad Request", "ignored".to_owned()),
                    404 => ("404 Not Found", "ignored".to_owned()),
                    500 => ("500 Server Error", "ignored".to_owned()),
                    0 => ("200 OK", "{}".to_owned()),
                    _ => ("200 OK", json!({"tools_version":n}).to_string()),
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
            }
        });
        Self {
            path,
            requests,
            version,
            server,
        }
    }

    fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }

    fn last(&self) -> String {
        self.requests.lock().unwrap().last().unwrap().clone()
    }
}

fn provide(name: &'static str, value: &'static str) -> Option<ProbeSupplier> {
    Some(Arc::new(move || {
        HashMap::from([(name.to_owned(), value.to_owned())])
    }))
}

#[tokio::test]
async fn probe_selects_only_requested_servers_and_seeds_without_refresh() {
    let catalog = Catalog::start().await;
    let other = Catalog::start().await;
    let seen = Arc::new(Mutex::new(vec![]));
    let issued = seen.clone();
    let v = Versions::new(move |id| issued.lock().unwrap().push(id.to_owned()));
    v.register_from_server_path("a", &catalog.path);
    v.register_from_server_path("b", &other.path);
    let ids = ["a".into(), "a".into(), "unregistered".into()];
    v.check_servers(&ids).await;
    assert_eq!(catalog.count(), 1);
    assert_eq!(other.count(), 0);
    assert_eq!(v.last_known_version("a").as_deref(), Some("1"));
    assert!(seen.lock().unwrap().is_empty());
    v.check_servers(&ids).await;
    assert_eq!(catalog.count(), 2);
    for n in [404, 0, 500] {
        catalog.version.store(n, Ordering::SeqCst);
        v.check_one("a").await;
        assert_eq!(v.last_known_version("a").as_deref(), Some("1"));
    }
    catalog.version.store(2, Ordering::SeqCst);
    v.check_one("a").await;
    assert_eq!(seen.lock().unwrap().as_slice(), ["a"]);
    v.unregister("a");
    assert!(!v.check_registered("a"));
    assert!(v.last_known_version("a").is_none());
    v.check_all().await;
    assert_eq!(seen.lock().unwrap().as_slice(), ["a", "b"]);
}

#[tokio::test]
async fn rate_limit_coalesces_concurrent_probes_but_never_suppresses_forced_checks() {
    let catalog = Catalog::start().await;
    let v = Versions::new(|_| {});
    v.register_from_server_path("a", &catalog.path);
    v.configure_probe_interval_ms(60_000);
    let subset = ["a".to_owned()];
    tokio::join!(v.check_all(), v.check_servers(&subset), v.check_all());
    assert_eq!(catalog.count(), 1);
    tokio::join!(v.check_one("a"), v.check_one("a"));
    assert_eq!(catalog.count(), 3);
    v.configure_probe_interval_ms(-1);
    assert_eq!(v.probe_interval_ms(), 0);
    v.check_all().await;
    assert_eq!(catalog.count(), 4);
}

#[tokio::test]
async fn explicit_headers_win_and_suppliers_are_read_at_probe_time() {
    let catalog = Catalog::start().await;
    let v = Versions::new(|_| {});
    let mut cfg = config("a", &catalog.path);
    cfg.auth_headers
        .insert("x-catalog".into(), "implicit".into());
    cfg.auth_query_params
        .insert("key".into(), "sensitive".into());
    v.register_from_server_path("a", &catalog.path);
    v.adopt_transport_headers(&cfg);
    v.check_one("a").await;
    assert!(catalog
        .last()
        .starts_with("get /mcp/car/tools/version http"));
    assert!(catalog.last().contains("x-catalog: implicit\r\n"));
    cfg.auth_headers.clear();
    v.adopt_transport_headers(&cfg);
    v.check_one("a").await;
    assert!(!catalog.last().contains("x-catalog"));
    v.register_probe_headers("a", provide("X-Catalog", "explicit"));
    v.register_probe_query_params("a", provide("tenant", "a+b/& c"));
    v.register_from_server_path("a", &catalog.path);
    v.adopt_transport_headers(&cfg);
    v.check_one("a").await;
    assert!(catalog
        .last()
        .starts_with("get /mcp/car/tools/version?tenant=a%2bb%2f%26+c http"));
    assert!(catalog.last().contains("x-catalog: explicit\r\n"));
    v.register_probe_headers("a", provide("X-Catalog", "rotated"));
    v.check_one("a").await;
    assert!(catalog.last().contains("x-catalog: rotated\r\n"));
    v.register_probe_headers("a", Some(Arc::new(|| panic!("no headers available"))));
    v.check_one("a").await;
    assert!(!catalog.last().contains("x-catalog"));
    assert_eq!(catalog.count(), 5);
}

#[tokio::test]
async fn changing_the_endpoint_forgets_automatically_adopted_credentials() {
    let first = Catalog::start().await;
    let next = Catalog::start().await;
    let v = Versions::new(|_| {});
    let mut cfg = config("a", &first.path);
    cfg.auth_headers
        .insert("Authorization".into(), "transport-only".into());
    v.register_from_server_path("a", &first.path);
    v.adopt_transport_headers(&cfg);
    v.register_from_server_path("a", &next.path);
    v.adopt_transport_headers(&cfg);
    v.check_one("a").await;
    assert_eq!(first.count(), 0);
    assert!(!next.last().contains("authorization"));
    assert!(!next.last().contains("transport-only"));
}

#[test]
fn version_endpoints_reject_non_http_and_inline_user_information() {
    for bad in ["stdio", " ", "file:///tmp/v", "https://user:pass@host/v"] {
        assert!(Versions::version_endpoint(bad).is_none());
    }
    assert_eq!(
        Versions::version_endpoint("https://host/root/%E7%9B%AE%E5%BD%95?auth=k#fragment")
            .as_deref(),
        Some("https://host/root/%E7%9B%AE%E5%BD%95/tools/version")
    );
}

#[tokio::test]
async fn failed_version_fetch_distinguishes_http_and_body_errors_without_echoing_auth() {
    let catalog = Catalog::start().await;
    let url = Versions::version_endpoint(&catalog.path).unwrap();
    let headers = HashMap::new();
    let params = HashMap::from([("key".to_string(), "sensitive-value".to_string())]);
    for (status, reason) in [
        (400, "HTTP 400"),
        (500, "HTTP 500"),
        (0, "no tools_version"),
    ] {
        catalog.version.store(status, Ordering::SeqCst);
        let error = Versions::fetch_version(&url, &headers, &params)
            .await
            .unwrap_err();
        assert!(error.message().contains(reason));
        assert!(!error.message().contains("sensitive-value"));
    }
}
