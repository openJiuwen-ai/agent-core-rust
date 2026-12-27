use super::{config, REGISTRY};
use futures::TryStreamExt;
use openjiuwen_core::models::{BaseModelClient, ModelRequestConfig, OpenAIModelClient};
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::Duration,
};

#[tokio::test]
async fn native_http_keeps_empty_looking_payloads_and_flushes_final_line() {
    let _guard = REGISTRY.lock().await;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut cfg = config();
    cfg.api_base = format!("http://{}/v1/", listener.local_addr().unwrap());
    cfg.timeout = 5.;
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut data = Vec::new();
        let mut byte = [0u8; 1];
        while !data.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).unwrap();
            data.push(byte[0]);
        }
        let head = String::from_utf8(data).unwrap().to_ascii_lowercase();
        assert!(head.starts_with("post /v1/chat/completions "));
        let n: usize = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length: "))
            .unwrap()
            .parse()
            .unwrap();
        stream.read_exact(&mut vec![0u8; n]).unwrap();
        let payload="data: {\"choices\":[{\"delta\":{\"content\":\" \"}}]}\r\ndata:{\"choices\":[{\"delta\":{\"content\":\"界\"}}]}";
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",payload.len()).unwrap();
        stream.write_all(payload.as_bytes()).unwrap();
    });
    let client = OpenAIModelClient::new(ModelRequestConfig::new("test"), cfg).unwrap();
    let frames = tokio::time::timeout(
        Duration::from_secs(8),
        client.stream("", &[], None).try_collect::<Vec<_>>(),
    )
    .await
    .unwrap()
    .unwrap();
    server.join().unwrap();
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0].content.as_deref(), Some(" "));
    assert_eq!(frames[1].content.as_deref(), Some("界"));
}
