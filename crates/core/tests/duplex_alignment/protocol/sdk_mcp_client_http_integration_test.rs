use openjiuwen_core::tools::{McpClient, McpTaskClientCapabilities, SdkMcpClient};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use tokio::{
    io::AsyncWriteExt,
    net::{TcpListener, TcpStream},
    sync::Barrier,
    time::{timeout, Duration},
};

#[derive(Default)]
struct Counts {
    sessions: AtomicUsize,
    expired: AtomicUsize,
    tools: AtomicUsize,
    polls: std::sync::Mutex<Vec<(String, String)>>,
    requests: std::sync::Mutex<Vec<(String, String)>>,
}

async fn answer(mut socket: TcpStream, counts: Arc<Counts>, parallel: Arc<Barrier>) {
    let Some((head, body)) = super::read_http_request(&mut socket).await else {
        return;
    };
    let method = body["method"].as_str().unwrap_or("");
    let mut session = head
        .lines()
        .find_map(|s| s.strip_prefix("mcp-session-id: "))
        .unwrap_or("")
        .to_owned();
    let mut status = "200 OK";
    let mut data = Value::Null;
    if head.starts_with("get ") {
        status = "405 Method Not Allowed";
    } else if head.starts_with("delete ") {
        status = "204 No Content";
    } else if method == "initialize" {
        let n = counts.sessions.fetch_add(1, Ordering::SeqCst) + 1;
        session = format!("s{n}");
        data = json!({"protocolVersion":body["params"]["protocolVersion"],
            "serverInfo":{"name":"local","version":"1"},"capabilities":{"tools":{}}});
    } else if method.starts_with("notifications/") {
        status = "202 Accepted";
    } else if method == "tools/call" {
        counts.tools.fetch_add(1, Ordering::SeqCst);
        let name = body["params"]["name"].as_str().unwrap();
        counts
            .requests
            .lock()
            .unwrap()
            .push((name.to_owned(), session.clone()));
        if name == "start-async" {
            assert_eq!(body["params"]["task"]["ttl"], 90_000);
            assert_eq!(body["params"]["_meta"]["scope"], "car");
            data = json!({"taskId":"bound-1","status":"working","pollInterval":10});
        } else if name == "simultaneous-failure" {
            parallel.wait().await;
            status = "404 Not Found";
        } else if name == "expired" && counts.expired.fetch_add(1, Ordering::SeqCst) == 0 {
            status = "404 Not Found";
        } else {
            if name == "parallel" {
                parallel.wait().await;
            }
            data = json!({"content":[{"type":"text","text":name}],"isError":false});
        }
    } else if method == "tasks/get" {
        let id = body["params"]["taskId"].as_str().unwrap();
        counts
            .polls
            .lock()
            .unwrap()
            .push((id.to_string(), session.clone()));
        if session == "s1" {
            parallel.wait().await;
            status = "404 Not Found";
        } else {
            data = json!({"taskId":id,"status":"completed","result":{"content":[{"type":"text","text":"done"}]}});
        }
    } else if method == "tools/list" {
        data = json!({"tools":[]});
    }
    let payload = if status == "200 OK" {
        json!({"jsonrpc":"2.0","id":body["id"],"result":data}).to_string()
    } else {
        String::new()
    };
    let header = if session.is_empty() {
        String::new()
    } else {
        format!("Mcp-Session-Id: {session}\r\n")
    };
    let response=format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n{payload}",payload.len());
    let _ = socket.write_all(response.as_bytes()).await;
}

async fn setup(id: &str) -> (Arc<SdkMcpClient>, Arc<Counts>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}/mcp", listener.local_addr().unwrap());
    let counts = Arc::new(Counts::default());
    let server_counts = counts.clone();
    let server = tokio::spawn(async move {
        let barrier = Arc::new(Barrier::new(2));
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(answer(socket, server_counts.clone(), barrier.clone()));
        }
    });
    let client = SdkMcpClient::from_config(super::config(id, &addr)).unwrap();
    client.connect(1, 4.0).await.unwrap();
    (client, counts, server)
}

#[tokio::test]
async fn parallel_calls_share_a_single_live_http_session() {
    let (client, counts, server) = setup("local-parallel").await;
    let args = json!({});
    let invoke = || client.call_tool("parallel", &args, 3.0);
    let (a, b) = timeout(Duration::from_secs(5), async {
        tokio::join!(invoke(), invoke())
    })
    .await
    .unwrap();
    assert_eq!(a.unwrap().into_string(), "parallel");
    assert_eq!(b.unwrap().into_string(), "parallel");
    assert_eq!(counts.sessions.load(Ordering::SeqCst), 1);
    assert_eq!(
        counts.requests.lock().unwrap().as_slice(),
        [
            ("parallel".into(), "s1".into()),
            ("parallel".into(), "s1".into())
        ]
    );
    client.disconnect(1.).await.unwrap();
    server.abort();
}

#[tokio::test]
async fn expiration_recovers_the_session_without_replaying_a_side_effect() {
    let (client, counts, server) = setup("local-expired").await;
    let recovery = Arc::new(AtomicUsize::new(0));
    let observed = recovery.clone();
    client
        .set_on_reconnect(Some(Arc::new(move |_| {
            observed.fetch_add(1, Ordering::SeqCst);
        })))
        .await;
    let result = client.call_tool("expired", &json!({}), 3.).await;
    assert!(result.is_err(), "expired operation was replayed");
    assert_eq!(counts.expired.load(Ordering::SeqCst), 1);
    let later = client.call_tool("later", &json!({}), 3.).await.unwrap();
    assert_eq!(later.into_string(), "later");
    assert_eq!(counts.sessions.load(Ordering::SeqCst), 2);
    assert_eq!(recovery.load(Ordering::SeqCst), 1);
    assert_eq!(
        counts.requests.lock().unwrap().as_slice(),
        [
            ("expired".into(), "s1".into()),
            ("later".into(), "s2".into())
        ]
    );
    client.disconnect(1.).await.unwrap();
    server.abort();
}

#[tokio::test]
async fn two_failures_on_one_generation_rebuild_once_without_replaying_either_tool() {
    let (client, counts, server) = setup("local-dual-failure").await;
    let args = json!({});
    let invoke = || client.call_tool("simultaneous-failure", &args, 3.);
    let (a, b) = tokio::join!(invoke(), invoke());
    assert!(a.is_err() && b.is_err());
    client.list_tools(3.).await.unwrap();
    assert_eq!(counts.sessions.load(Ordering::SeqCst), 2);
    assert_eq!(counts.tools.load(Ordering::SeqCst), 2);
    assert!(counts
        .requests
        .lock()
        .unwrap()
        .iter()
        .all(|(_, sid)| sid == "s1"));
    client.disconnect(1.).await.unwrap();
    server.abort();
}

#[tokio::test]
async fn task_id_survives_a_poll_expiring_during_a_concurrent_tool_call() {
    let (client, counts, server) = setup("local-poll").await;
    let task = client
        .create_task("start-async", &json!({}), Some(&json!({"scope":"car"})), 3.)
        .await
        .unwrap();
    assert_eq!(task.task_id, "bound-1");
    let args = json!({});
    let (sibling, reply) = tokio::join!(
        client.call_tool("parallel", &args, 3.),
        client.get_task(&task.task_id)
    );
    assert_eq!(sibling.unwrap().into_string(), "parallel");
    let result = reply.unwrap();
    assert_eq!(result.task_id, task.task_id);
    assert_eq!(result.final_result.unwrap()["content"][0]["text"], "done");
    assert_eq!(counts.tools.load(Ordering::SeqCst), 2);
    assert_eq!(counts.sessions.load(Ordering::SeqCst), 2);
    assert_eq!(
        counts.polls.lock().unwrap().as_slice(),
        [
            ("bound-1".into(), "s1".into()),
            ("bound-1".into(), "s2".into())
        ]
    );
    client.disconnect(1.).await.unwrap();
    server.abort();
}
