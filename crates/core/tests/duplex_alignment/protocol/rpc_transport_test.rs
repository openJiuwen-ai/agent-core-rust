use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};
async fn read_request(socket: &mut TcpStream) -> Value {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        let n = socket.read(&mut chunk).await.unwrap();
        assert_ne!(n, 0);
        buf.extend_from_slice(&chunk[..n]);
        let Some(pos) = buf.windows(4).position(|v| v == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&buf[..pos]).to_ascii_lowercase();
        assert!(head.starts_with("post "));
        let len: usize = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length: "))
            .unwrap()
            .parse()
            .unwrap();
        if buf.len() >= pos + 4 + len {
            return serde_json::from_slice(&buf[pos + 4..pos + 4 + len]).unwrap();
        }
    }
}
#[tokio::test]
async fn only_typed_requests_may_omit_body_id_or_read_headers() {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}/rpc", server.local_addr().unwrap())).unwrap();
    let task = tokio::spawn(async move {
        for _ in 0..3 {
            let (mut peer, _) = server.accept().await.unwrap();
            let body = read_request(&mut peer).await;
            assert!(body.get("id").is_some());
            peer.write_all(b"HTTP/1.1 200 OK\r\nMcp-Session-Id: private\r\nContent-Length: 13\r\nConnection: close\r\n\r\n{\"result\":{}}").await.unwrap();
        }
    });
    let wire = HttpRpcTransport::new().unwrap();
    for method in ["tools/version", "notifications/initialized", "tools/call"] {
        let req = RpcRequest::new(
            url.clone(),
            Attributes::new(),
            method,
            json!({}),
            Duration::from_secs(2),
        );
        let mut data = Vec::new();
        let token = wire
            .exchange(
                req,
                &mut RpcFrames::new(&mut || {}, &mut |v| {
                    data.push(v);
                    Ok(false)
                }),
            )
            .await
            .unwrap();
        assert!(token.is_none());
        assert_eq!(data, [json!({})]);
    }
    task.await.unwrap();
}

#[tokio::test]
async fn delayed_headers_do_not_hide_sent_state_or_allow_a_second_post() {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}/rpc", server.local_addr().unwrap())).unwrap();
    let wire = HttpRpcTransport::new().unwrap();
    let observed = Arc::new(Notify::new());
    let notice = observed.clone();
    let sender = tokio::spawn(async move {
        let req = RpcRequest::new(
            url,
            Attributes::new(),
            "tools/call",
            json!({}),
            Duration::from_secs(2),
        );
        wire.exchange(
            req,
            &mut RpcFrames::new(&mut || notice.notify_one(), &mut |_| Ok(false)),
        )
        .await
    });
    let (mut peer, _) = timeout(Duration::from_secs(1), server.accept())
        .await
        .unwrap()
        .unwrap();
    let body = read_request(&mut peer).await;
    assert_eq!(body["method"], "tools/call");
    timeout(Duration::from_secs(1), observed.notified())
        .await
        .unwrap();
    assert!(!sender.is_finished());
    drop(peer);
    let failure = sender.await.unwrap().unwrap_err();
    assert_eq!(failure.evidence, SendEvidence::Unknown);
    assert!(timeout(Duration::from_millis(50), server.accept())
        .await
        .is_err());
}
