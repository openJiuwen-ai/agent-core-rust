use super::*;
#[tokio::test(start_paused = true)]
async fn release_observer_waiting_for_stop_does_not_block_shutdown() {
    let s = Scenario::new("{}").await;
    let r = s.user("running").await;
    let (release, stop) = tokio::join!(s.session.released(), s.agent.stop("CANCEL"));
    assert_eq!(release.status, "APPLIED");
    assert_eq!(stop.status, "APPLIED");
    assert_eq!(r.completed().await.status, "CANCELLED");
    assert_eq!(s.agent.stop("DRAIN").await, stop);
}
