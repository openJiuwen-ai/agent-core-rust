use super::*;
#[tokio::test(start_paused = true)]
async fn caller_cancellation_does_not_lose_shared_open_or_shutdown() {
    let ports = Arc::new(RecordingPorts::default());
    let agent = SessionEngine::start(definition("{}"), ports.bindings()).unwrap();
    let a = agent.clone();
    let task = tokio::spawn(async move { a.open_session(scope(), Attributes::new()).await });
    tokio::task::yield_now().await;
    task.abort();
    let s = agent
        .open_session(scope(), Attributes::new())
        .await
        .unwrap();
    assert_eq!(ports.loads.load(std::sync::atomic::Ordering::SeqCst), 1);
    let _ = s.submit(input("u"));
    pump().await;
    let a = agent.clone();
    let task = tokio::spawn(async move { a.stop("CANCEL").await });
    tokio::task::yield_now().await;
    task.abort();
    assert_eq!(agent.stop("CANCEL").await.status, "APPLIED");
    assert_eq!(s.released().await.status, "APPLIED");
}
