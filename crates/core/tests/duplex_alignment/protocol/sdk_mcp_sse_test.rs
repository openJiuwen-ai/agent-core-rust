use super::{config, read_http_request};
use openjiuwen_core::tools::{McpClient, SdkMcpClient};
use serde_json::{json, Value};
use tokio::{
    io::AsyncWriteExt,
    net::{TcpListener, TcpStream},
    sync::oneshot,
    time::{timeout, Duration},
};

async fn accept(listener: &TcpListener) -> (TcpStream, String, Value) {
    let (mut socket, _) = timeout(Duration::from_secs(4), listener.accept())
        .await
        .unwrap()
        .unwrap();
    let (header, body) = read_http_request(&mut socket).await.unwrap();
    assert!(header.contains("x-mcp-auth: tenant-a\r\n"));
    (socket, header, body)
}

async fn finish(mut socket: TcpStream) {
    socket
        .write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
}

async fn event(stream: &mut TcpStream, request: &Value, result: Value) {
    let msg = json!({"jsonrpc":"2.0","id":request["id"],"result":result});
    let data = format!("event: message\r\ndata: {msg}\r\n\r\n");
    for slice in data.as_bytes().chunks(7) {
        stream.write_all(slice).await.unwrap();
    }
}

async fn request(listener: &TcpListener, method: &str) -> Value {
    let (socket, header, msg) = accept(listener).await;
    assert!(header.starts_with("post /api/inbox?sid=session1&tenant=car http/1.1"));
    assert_eq!(msg["method"], method);
    finish(socket).await;
    msg
}

async fn begin(listener: &TcpListener) -> TcpStream {
    let (mut events, header, _) = accept(listener).await;
    assert!(header.starts_with("get /api/events?existing=1&tenant=car http/1.1"));
    assert!(header.contains("accept: text/event-stream"));
    events.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n: keep-alive\r\n\r\nevent: end").await.unwrap();
    events
        .write_all(b"point\r\ndata: inbox?sid=session1\r\n\r\n")
        .await
        .unwrap();
    let (post, _, init) = accept(listener).await;
    assert_eq!(init["method"], "initialize");
    // 服务端可以在 POST 获得 202 之前就在另一条连接上发出响应。
    event(
        &mut events,
        &init,
        json!({"protocolVersion":"2024-11-05","capabilities":{}}),
    )
    .await;
    finish(post).await;
    request(listener, "notifications/initialized").await;
    events
}

fn sdk(listener: &TcpListener, id: &str) -> std::sync::Arc<SdkMcpClient> {
    let mut cfg = config(
        id,
        &format!(
            "http://{}/api/events?existing=1",
            listener.local_addr().unwrap()
        ),
    );
    cfg.client_type = "sse".into();
    cfg.auth_headers
        .insert("X-Mcp-Auth".into(), "tenant-a".into());
    cfg.auth_query_params.insert("tenant".into(), "car".into());
    SdkMcpClient::from_config(cfg).unwrap()
}

#[tokio::test]
async fn same_stream_correlates_out_of_order_answers_and_ignores_abandoned_requests() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = sdk(&listener, "sse-parallel");
    let (started, start_rx) = oneshot::channel();
    let server = tokio::spawn(async move {
        let mut stream = begin(&listener).await;
        let abandoned = request(&listener, "tools/call").await;
        started.send(()).unwrap();
        let first = request(&listener, "tools/call").await;
        let second = request(&listener, "tools/call").await;
        for call in [abandoned, second, first] {
            let name = &call["params"]["name"];
            event(
                &mut stream,
                &call,
                json!({"content":[{"type":"text","text":name}]}),
            )
            .await;
        }
        let read = request(&listener, "resources/read").await;
        event(&mut stream, &read, json!({"contents":[{"text":"文本"}]})).await;
    });
    client.connect(1, 3.0).await.unwrap();
    let old = client.clone();
    let abandoned = tokio::spawn(async move { old.call_tool("取消", &json!({}), 3.0).await });
    start_rx.await.unwrap();
    abandoned.abort();
    assert!(abandoned.await.unwrap_err().is_cancelled());
    let args = json!({});
    let (a, b) = tokio::join!(
        client.call_tool("甲", &args, 3.),
        client.call_tool("乙", &args, 3.)
    );
    assert_eq!(a.unwrap().into_string(), "甲");
    assert_eq!(b.unwrap().into_string(), "乙");
    let contents = client.read_resource("car://local", 3.).await.unwrap();
    assert_eq!(contents[0]["text"], "文本");
    client.disconnect(1.).await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn eof_after_post_never_replays_mutation_on_new_sse_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = sdk(&listener, "sse-uncertain");
    let server = tokio::spawn(async move {
        let stream = begin(&listener).await;
        let write = request(&listener, "tools/call").await;
        assert_eq!(write["params"]["name"], "once");
        drop(stream);
        let mut next = begin(&listener).await;
        let list = request(&listener, "tools/list").await;
        event(&mut next, &list, json!({"tools":[]})).await;
    });
    client.connect(1, 3.0).await.unwrap();
    assert!(client.call_tool("once", &json!({}), 3.).await.is_err());
    assert!(client.list_tools(3.).await.unwrap().is_empty());
    client.disconnect(1.).await.unwrap();
    server.await.unwrap();
}
