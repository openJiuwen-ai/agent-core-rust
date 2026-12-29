use super::*;
use crate::store::checkpoint::{Checkpointer, SessionSnapshot};

fn scope(session: &str) -> Scope {
    Scope {
        tenant_id: "tenant".into(),
        agent_id: "agent".into(),
        device_id: "local".into(),
        session_id: session.into(),
    }
}

fn segment(scope: &Scope, revision: u64) -> Write {
    let user = Message::user(format!("u{revision}"), format!("问题{revision}"));
    let assistant = Message {
        role: "A".into(),
        ..Message::user(format!("a{revision}"), format!("答复{revision}"))
    };
    Write {
        scope: scope.clone(),
        commit_id: format!("commit-{revision}"),
        revision,
        expected_revision: revision - 1,
        parts: Attributes::from([
            (format!("history/{}", user.id), user.content.clone()),
            (
                format!("history/{}", assistant.id),
                assistant.content.clone(),
            ),
            ("environment.locale".into(), "zh".into()),
            ("reference.ticket".into(), "7".into()),
        ]),
        segment: vec![user, assistant],
    }
}

#[test]
fn snapshot_preserves_duplex_identity_and_omits_unfinished_tool_plans() {
    let mut write = segment(&scope("codec"), 1);
    let call = |id: &str| Call {
        call_id: id.into(),
        name: "echo".into(),
        arguments_json: r#"{"n":1}"#.into(),
    };
    write.segment[1].calls = vec![call("done"), call("lost")];
    let tool = Message {
        role: "T".into(),
        delivery_id: Some("delivery".into()),
        call_id: Some("done".into()),
        version: 9,
        prepared_text: Some("收到".into()),
        metadata_json: r#"{"tag":"中文"}"#.into(),
        ..Message::user("t", r#""带引号的回执""#)
    };
    let interrupted = Message {
        role: "A".into(),
        incomplete: true,
        ..Message::user("partial", "已收到[incomplete_say]")
    };
    let original = Snapshot {
        revision: 2,
        history: vec![
            write.segment[0].clone(),
            write.segment[1].clone(),
            tool,
            interrupted,
        ]
        .into(),
        references: Attributes::from([("ticket".into(), "7".into())]),
        environment: Attributes::from([("locale".into(), "zh".into())]),
        degraded: false,
    };
    let encoded = codec::encode(&original, "commit").unwrap();
    let (restored, id) = codec::decode(encoded).unwrap();
    assert_eq!(id, "commit");
    assert_eq!(restored.history[1].calls, [call("done")]);
    assert!(restored.history[1].incomplete);
    assert_eq!(&restored.history[2..], &original.history[2..]);
    assert_eq!(restored.references, original.references);
    assert_eq!(restored.environment, original.environment);
    let (again, _) = codec::decode(codec::encode(&restored, "commit").unwrap()).unwrap();
    assert_eq!(again.history, restored.history);
    let mut broken = codec::encode(&restored, "commit").unwrap();
    broken[2].metadata.as_mut().unwrap()["delivery_id"] = Value::Null;
    assert!(codec::decode(broken).is_err());
}

#[tokio::test]
async fn reversed_writes_stop_and_late_ack_never_lose_or_resurrect_history() {
    let scope = scope("ordered");
    let session = HostSession::new(Some(&scope.session_id));
    let checkpoints = Checkpoints::default();
    let writer = checkpoints.bind(&scope, &session).unwrap();
    assert_eq!(writer.load(0).await.unwrap().revision, 0);
    let first = segment(&scope, 1);
    let second = segment(&scope, 2);
    writer.publish(&first).unwrap();
    writer.publish(&second).unwrap();
    assert_eq!(
        writer.persist(&second).await.unwrap().len(),
        second.parts.len()
    );
    let duplicate = writer.persist(&first).await.unwrap();
    assert!(duplicate
        .values()
        .all(|r| r.status == "DUPLICATE" && r.version == 1));
    let (stored, _) = writer.read().await.unwrap();
    assert_eq!(stored.history.len(), 4);
    assert_eq!(stored.revision, 2);
    let third = segment(&scope, 3);
    writer.publish(&third).unwrap();
    checkpoints.stop().await;

    let next = Checkpoints::default();
    let fresh = next.bind(&scope, &session).unwrap();
    assert!(fresh.load(4).await.is_err());
    let restored = fresh.load(3).await.unwrap();
    assert_eq!(restored.history.len(), 6);
    assert_eq!(restored.references["ticket"], "7");
    assert_eq!(restored.environment["locale"], "zh");
    next.clear(&scope).await.unwrap();
    assert!(writer.persist(&third).await.is_err());
    assert!(fresh.persist(&third).await.is_err());
    let reopened = checkpoints.bind(&scope, &session).unwrap();
    assert!(reopened.load(0).await.unwrap().history.is_empty());
}

#[derive(Default)]
struct UnreliableStore {
    record: Mutex<Option<SessionSnapshot>>,
    writes: AtomicU32,
}

#[async_trait]
impl Checkpointer for UnreliableStore {
    async fn save(&self, _: &str, snapshot: &SessionSnapshot) -> Result<(), BaseError> {
        let attempt = self.writes.fetch_add(1, Ordering::Relaxed);
        if attempt == 0 {
            return Err(controller_error("write failed before commit"));
        }
        *lock(&self.record) = Some(snapshot.clone());
        Err(controller_error("acknowledgement lost after commit"))
    }

    async fn recover(&self, _: &str) -> Result<Option<SessionSnapshot>, BaseError> {
        Ok(lock(&self.record).clone())
    }

    async fn clear(&self, _: &str) -> Result<(), BaseError> {
        Err(controller_error("clear failed"))
    }
}

#[tokio::test]
async fn storage_errors_require_readback_and_corrupt_history_is_never_overwritten() {
    let scope = scope("failure");
    let store = Arc::new(UnreliableStore::default());
    let mut session = HostSession::new(Some(&scope.session_id));
    session.set_checkpointer(Some(store.clone()));
    let checkpoints = Checkpoints::default();
    let writer = checkpoints.bind(&scope, &session).unwrap();
    let first = segment(&scope, 1);
    writer.publish(&first).unwrap();
    for expected in ["FAILED", "DUPLICATE"] {
        assert!(writer.persist(&first).await.is_err());
        let receipts = writer.lookup(&first.commit_id).await.unwrap();
        assert_eq!(receipts.len(), first.parts.len());
        assert!(receipts.values().all(|r| r.status == expected));
    }
    assert!(checkpoints.clear(&scope).await.is_err());
    checkpoints.stop().await;
    assert_eq!(store.writes.load(Ordering::Relaxed), 2);
    lock(&store.record).as_mut().unwrap().version += 1;
    let fresh = checkpoints.bind(&scope, &session).unwrap();
    assert!(fresh.load(0).await.is_err());
    *lock(&store.record) = Some(SessionSnapshot::from_messages(&[]));
    assert!(fresh.load(0).await.is_err());
    checkpoints.stop().await;
    assert_eq!(store.writes.load(Ordering::Relaxed), 2);
}
