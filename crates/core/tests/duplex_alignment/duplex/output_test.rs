use super::*;
#[tokio::test(start_paused = true)]
async fn lost_ack_cannot_replay_the_prefix_or_block_the_next_seal() {
    let s = Scenario::new(r#"{"ackMs":25}"#).await;
    s.slow_output
        .store(true, std::sync::atomic::Ordering::SeqCst);
    s.user("u").await;
    s.chunk(1, "prefix", false).await;
    s.end(2, "prefix", vec![]).await;
    assert_eq!(s.history(), "UA");
    assert!(s.seals.lock().unwrap().is_empty());
    s.slow_output
        .store(false, std::sync::atomic::Ordering::SeqCst);
    s.user("v").await;
    s.finish("next", vec![]).await;
    assert_eq!(*s.said.lock().unwrap(), ["prefix"]);
    advance(26).await;
    assert_eq!(*s.said.lock().unwrap(), ["prefix", "next"]);
    let seals = s.seals.lock().unwrap();
    assert_eq!(seals.len(), 2);
    assert_eq!(seals[0].1, 1);
    assert_eq!(seals[1].0, "v");
}
