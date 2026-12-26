use super::*;
#[derive(Default)]
struct Partial {
    writes: Mutex<Vec<Write>>,
    lookup: Mutex<Vec<String>>,
}
#[async_trait]
impl Context for Partial {
    async fn persist(&self, write: &Write) -> PortResult<Receipts> {
        let mut writes = self.writes.lock().unwrap();
        writes.push(write.clone());
        Ok(write
            .parts
            .keys()
            .take(1)
            .map(|k| (k.clone(), Receipt::applied(k, write.revision)))
            .collect())
    }
    async fn lookup(&self, id: &str) -> PortResult<Receipts> {
        self.lookup.lock().unwrap().push(id.into());
        Ok(self.writes.lock().unwrap()[0]
            .parts
            .keys()
            .map(|k| (k.clone(), Receipt::new(k, "FAILED", "", 1)))
            .collect())
    }
}
#[tokio::test(start_paused = true)]
async fn only_missing_parts_are_repaired_after_unknown_is_resolved() {
    let port = Arc::new(Partial::default());
    let context = port.clone();
    let s = Scenario::custom(
        Definition {
            role: "DA".into(),
            ..definition(r#"{"retryMs":5}"#)
        },
        |_, b| b.context_factory = Arc::new(move |_, _| context.clone()),
    )
    .await;
    let r = s.user("u").await;
    s.finish("ok", vec![]).await;
    assert!(s.replies.lock().unwrap().is_empty());
    assert_eq!(port.lookup.lock().unwrap().len(), 1);
    advance(6).await;
    assert_eq!(r.completed().await.status, "REPLIED");
    let writes = port.writes.lock().unwrap();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[0].commit_id, writes[1].commit_id);
    assert_eq!(writes[1].parts.len(), 1);
    assert_eq!(writes[0].segment, writes[1].segment);
}
#[tokio::test(start_paused = true)]
async fn terminal_retry_uses_the_same_receipt_id_without_relaunching() {
    let s = domain(r#"{"retryMs":25}"#).await;
    s.refuse_replies
        .store(1, std::sync::atomic::Ordering::SeqCst);
    let r = s.user("one").await;
    s.finish("ok", vec![]).await;
    advance(26).await;
    assert_eq!(r.completed().await.status, "REPLIED");
    let replies = s.replies.lock().unwrap();
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0].receipt_id, replies[1].receipt_id);
    assert_eq!(s.count(), 1);
}
