use super::*;
use futures::{stream, StreamExt};
use openjiuwen_core::tools::{
    register_mcp_transport, with_list_tools_meta, McpClient, McpDynamicAuthHeaders,
    McpHttpResponse, McpHttpWire, McpServerVersionCheck, SdkMcpClient,
    WireBackedMcpClientTransport,
};
use reqwest::{header::HeaderValue, StatusCode};
use tokio::{io::AsyncWriteExt, net::TcpListener};

struct HostWire {
    epoch: usize,
    requests: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl McpHttpWire for HostWire {
    async fn execute(&self, request: reqwest::Request) -> Result<McpHttpResponse, String> {
        let mut response = McpHttpResponse {
            status: StatusCode::OK,
            headers: Default::default(),
            body: stream::empty().boxed(),
        };
        let sid = format!("session-{}", self.epoch);
        assert_eq!(
            request.headers()["x-tenant"],
            format!("auth-{}", self.epoch)
        );
        assert!(request.headers()["x-tenant"].is_sensitive());
        if request.method() == reqwest::Method::DELETE {
            assert_eq!(request.headers()["Mcp-Session-Id"], sid);
            response.status = StatusCode::NO_CONTENT;
            return Ok(response);
        }
        let body: Value =
            serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap();
        let method = body["method"].as_str().unwrap();
        self.requests
            .lock()
            .unwrap()
            .push(format!("{method}@{}", self.epoch));
        if method != "initialize" {
            assert_eq!(request.headers()["Mcp-Session-Id"], sid);
        }
        let result = match method {
            "initialize" => {
                assert!(request.headers().get("Mcp-Session-Id").is_none());
                response
                    .headers
                    .insert("Mcp-Session-Id", HeaderValue::from_str(&sid).unwrap());
                json!({"protocolVersion":"2025-06-18","capabilities":{}})
            }
            "notifications/initialized" => {
                response.status = StatusCode::ACCEPTED;
                return Ok(response);
            }
            "tools/list" => {
                assert_eq!(body["params"]["_meta"]["catalog"], "scoped");
                if self.epoch == 1 {
                    response.status = StatusCode::NOT_FOUND;
                    return Ok(response);
                }
                json!({"tools":[{"name":"车窗","inputSchema":{"type":"object"}}]})
            }
            "tasks/get" => json!({"taskId":body["params"]["taskId"],"status":"working"}),
            other => panic!("unexpected RPC {other}"),
        };
        let reply = json!({"jsonrpc":"2.0","id":body["id"],"result":result});
        let frames = format!(": ping\n\ndata: {{\"jsonrpc\":\"2.0\",\"id\":\"other\",\"result\":{{}}}}\n\ndata: {reply}\n\n");
        response.headers.insert(
            "Content-Type",
            HeaderValue::from_static("text/event-stream"),
        );
        let parts = frames
            .into_bytes()
            .chunks(5)
            .map(|b| Ok(b.to_vec()))
            .collect::<Vec<_>>();
        // 匹配本次请求后必须释放响应体，不能等待远端结束整个事件流。
        response.body = stream::iter(parts).chain(stream::pending()).boxed();
        Ok(response)
    }
}

#[tokio::test]
async fn reconnect_rebuilds_a_registered_wire_and_probes_with_its_own_headers() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!(
        "http://{}/api/mcp?session=private",
        listener.local_addr().unwrap()
    );
    let probe = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let (head, _) = read_http_request(&mut socket).await.unwrap();
        assert!(head.starts_with("get /api/mcp/tools/version http"));
        assert!(head.contains("x-tenant: auth-2\r\n"));
        let body = json!({"tools_version":"rev-a"}).to_string();
        socket
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
    });
    let server = "host-wire-test";
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    McpDynamicAuthHeaders::register(Some(Arc::new(move |id: &str, _: &str| {
        if id != server {
            return None;
        }
        let epoch = calls.fetch_add(1, Ordering::SeqCst) + 1;
        Some(HashMap::from([(
            "X-Tenant".into(),
            format!("auth-{epoch}"),
        )]))
    })));
    let recorded = Arc::new(Mutex::new(vec![]));
    let requests = recorded.clone();
    let first = register_mcp_transport("bridge".into(), |_| None);
    let current = register_mcp_transport("bridge".into(), move |cfg| {
        if cfg.server_id != server {
            return None;
        }
        let epoch = cfg.auth_headers["X-Tenant"]
            .strip_prefix("auth-")
            .unwrap()
            .parse()
            .unwrap();
        let wire = HostWire {
            epoch,
            requests: requests.clone(),
        };
        Some(WireBackedMcpClientTransport::with_wire(
            wire,
            Duration::from_secs(1),
            cfg.clone(),
        ))
    });
    assert!(!first.clear_if_current());
    let versions = Arc::new(McpServerVersionCheck::new(|_| {}));
    let client =
        SdkMcpClient::from_config_with_versions(config(server, &url), versions.clone()).unwrap();
    client.connect(1, 2.).await.unwrap();
    let meta = serde_json::Map::from_iter([("catalog".into(), json!("scoped"))]);
    let tools = with_list_tools_meta(Some(meta), client.list_tools(2.))
        .await
        .unwrap();
    assert_eq!(tools[0].name(), "车窗");
    assert_eq!(
        versions.last_known_version(server).as_deref(),
        Some("rev-a")
    );
    let task = client
        .send_custom_request("tasks/get", &json!({"taskId":"t-1"}), 1.)
        .await
        .unwrap();
    assert_eq!(task["taskId"], "t-1");
    client.disconnect(1.).await.unwrap();
    McpDynamicAuthHeaders::clear();
    assert!(current.clear_if_current());
    assert!(!current.clear_if_current());
    assert_eq!(count.load(Ordering::SeqCst), 2);
    assert_eq!(
        recorded.lock().unwrap().as_slice(),
        [
            "initialize@1",
            "notifications/initialized@1",
            "tools/list@1",
            "initialize@2",
            "notifications/initialized@2",
            "tools/list@2",
            "tasks/get@2",
        ]
    );
    probe.await.unwrap();
}
