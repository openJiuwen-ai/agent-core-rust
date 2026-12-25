use super::*;
async fn receive(
    chunks: Vec<Vec<u8>>,
    closed: bool,
    limit: Duration,
    end_after_one: bool,
) -> (RpcResult<Option<String>>, Vec<Value>, usize) {
    let count = Arc::new(AtomicUsize::new(0));
    let marker = count.clone();
    let wire = McpHttp::bind(
        |_| panic!("unexpected fallback"),
        move |_, cb| {
            for chunk in &chunks {
                cb.data(chunk.clone());
            }
            if closed {
                cb.complete();
            }
            let cancel = marker.clone();
            Ok(Box::new(move || {
                cancel.fetch_add(1, Ordering::SeqCst);
                drop(cb);
            }))
        },
    );
    let req = RpcRequest::new(address(), Attributes::new(), "tools/call", json!({}), limit);
    let mut values = Vec::new();
    let mut sent = false;
    let result = wire
        .exchange(
            req,
            &mut RpcFrames::new(&mut || sent = true, &mut |v| {
                values.push(v);
                Ok(end_after_one)
            }),
        )
        .await;
    assert!(sent);
    (result, values, count.load(Ordering::SeqCst))
}

#[tokio::test]
async fn heartbeat_split_crlf_utf8_and_multiple_data_lines() {
    let wire = ": ready\r\n\r\ndata: {\"result\":\r\ndata: \"你好\"}\r\n\r\n";
    let (out, values, cancel) = receive(
        wire.bytes().map(|b| vec![b]).collect(),
        true,
        Duration::from_secs(1),
        false,
    )
    .await;
    assert!(out.is_ok());
    assert_eq!(values, [json!("你好")]);
    assert_eq!(cancel, 0);
}
#[tokio::test]
async fn terminal_cancels_without_processing_later_garbage() {
    let (out, values, cancel) = receive(
        vec![b"data: {\"result\":1}\n\ndata: not-json\n\n".to_vec()],
        false,
        Duration::from_secs(1),
        true,
    )
    .await;
    assert!(out.is_ok());
    assert_eq!(values, [json!(1)]);
    assert_eq!(cancel, 1);
}
#[tokio::test]
async fn overflow_and_elapsed_budget_cancel_producer_once() {
    let (out, _, cancel) = receive(
        vec![vec![b'x'; 4 * 1024 * 1024 + 1]],
        false,
        Duration::from_secs(1),
        false,
    )
    .await;
    assert!(out.is_err());
    assert_eq!(cancel, 1);
    let (out, _, cancel) = receive(vec![], false, Duration::ZERO, false).await;
    let timeout = out.unwrap_err();
    assert_eq!(timeout.evidence, SendEvidence::Unknown);
    assert!(timeout.retryable && !timeout.peer_responded);
    assert_eq!(timeout.payload, Some(json!({"error":"Request timed out"})));
    assert_eq!(cancel, 1);
}
#[tokio::test]
async fn evidence_and_private_data_filtering() {
    let lost = check_status(0).unwrap_err();
    assert!(lost.retryable && !lost.peer_responded);
    let denied = check_status(403).unwrap_err();
    assert!(!denied.retryable && denied.peer_responded);
    assert_eq!(denied.evidence, SendEvidence::NotExecuted);
    let (error, _, _) = receive(
        vec![br#"{"error":{"code":-32601,"message":"unknown","data":"private"}}"#.to_vec()],
        true,
        Duration::from_secs(1),
        false,
    )
    .await;
    let error = error.unwrap_err();
    assert!(error.peer_responded);
    assert_eq!(
        error.payload,
        Some(json!({"code":-32601,"message":"unknown"}))
    );
}
