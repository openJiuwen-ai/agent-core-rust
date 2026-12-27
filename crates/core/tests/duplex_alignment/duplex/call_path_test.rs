use super::*;
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_runtime_drives_stream_and_commit_from_public_ports() {
    let s = Scenario::custom(definition("{}"), |_, b| {
        b.model = Arc::new(call_path_probe::Echo)
    })
    .await;
    let r = s.session.submit(input("roundtrip"));
    let result = tokio::time::timeout(Duration::from_secs(3), r.completed())
        .await
        .unwrap();
    assert_eq!(result.status, "COMMITTED");
    assert_eq!(s.agent.stop("DRAIN").await.status, "APPLIED");
    assert_eq!(s.history(), "UA");
    assert_eq!(*s.said.lock().unwrap(), ["roundtrip"]);
}
