use super::*;
use tokio::sync::Notify;

struct Editor {
    mode: &'static str,
    requests: Mutex<Vec<ArchiveRequest>>,
    held: Notify,
}

#[async_trait]
impl ArchiveEngine for Editor {
    async fn prepare_archive(&self, request: ArchiveRequest) -> PortResult<ArchiveResult> {
        assert!(request.live.active());
        let first = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(request.clone());
            requests.len() == 1
        };
        let mut key = request.key;
        let mut segment = request.draft.segment;
        for m in &mut segment {
            m.content = format!("saved-{}", m.role);
            m.metadata_json = r#"{"tag":1}"#.into();
        }
        match self.mode {
            "hold" if first => self.held.notified().await,
            "key" => key.proposal += 1,
            "size" => segment.clear(),
            "order" => segment.reverse(),
            "failure" => return Err(PortError::invalid("editor")),
            "identity" => segment[1].incomplete = true,
            "json" => segment[1].metadata_json = "bad".into(),
            "array" => segment[1].metadata_json = "[]".into(),
            "duplicate" => segment[1].metadata_json = r#"{"tag":1,"tag":2}"#.into(),
            "reserved" => segment[1].metadata_json = r#"{"version":9}"#.into(),
            _ => {}
        }
        Ok(ArchiveResult { key, segment })
    }
}

struct Store {
    editor: Arc<Editor>,
    ports: Arc<RecordingPorts>,
}
#[async_trait]
impl Context for Store {
    fn archive_engine(&self) -> Option<Arc<dyn ArchiveEngine>> {
        Some(self.editor.clone())
    }
    async fn persist(&self, write: &Write) -> PortResult<Receipts> {
        let receipts = self.ports.persist(write).await?;
        if self.editor.mode == "repair" && self.ports.writes.lock().unwrap().len() == 1 {
            return Err(PortError::invalid("timeout"));
        }
        Ok(receipts)
    }
    async fn lookup(&self, id: &str) -> PortResult<Receipts> {
        let writes = self.ports.writes.lock().unwrap();
        assert_eq!(id, writes[0].commit_id);
        Ok(writes[0]
            .parts
            .keys()
            .map(|k| {
                let status = if k == "history/u" {
                    "FAILED"
                } else {
                    "APPLIED"
                };
                (k.clone(), Receipt::new(k, status, "", 1))
            })
            .collect())
    }
}

async fn setup(mode: &'static str, config: &str) -> (Scenario, Arc<Editor>) {
    let editor = Arc::new(Editor {
        mode,
        requests: Mutex::default(),
        held: Notify::new(),
    });
    let s = Scenario::custom(definition(config), |ports, b| {
        let port = Arc::new(Store {
            editor: editor.clone(),
            ports: ports.clone(),
        });
        b.context_factory = Arc::new(move |_, _| port.clone());
    })
    .await;
    (s, editor)
}

#[tokio::test(start_paused = true)]
async fn only_history_receives_approved_user_tool_and_assistant_edits() {
    let (s, editor) = setup("edit", "{}").await;
    s.turn("u", vec![call("c")]).await;
    s.tool(0, "wire").await;
    assert_eq!(
        s.last()
            .view
            .history
            .iter()
            .map(|m| m.content.as_str())
            .collect::<Vec<_>>(),
        ["saved-U", "saved-A"]
    );
    assert_eq!(s.bodies(), ["wire"]);
    s.finish("heard", vec![]).await;
    assert_eq!(&*s.said.lock().unwrap(), &["heard"]);
    assert_eq!(s.history(), "UATA");
    let requests = editor.requests.lock().unwrap();
    let writes = s.writes.lock().unwrap();
    assert_eq!(requests.len(), 2);
    for (i, (request, write)) in requests.iter().zip(writes.iter()).enumerate() {
        assert_eq!(request.key.commit_id, write.commit_id);
        assert_eq!(request.key.base_revision, i as u64);
        assert_eq!(request.key.proposal, i as u64 + 1);
        assert_eq!(request.key.scope, scope());
        assert!(!request.live.active());
        for row in &write.segment {
            assert_eq!(row.content, format!("saved-{}", row.role));
            assert_eq!(write.parts[&format!("history/{}", row.id)], row.content);
            assert_eq!(row.metadata_json, r#"{"tag":1}"#);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn invalid_archive_falls_back_to_the_entire_original_write() {
    for mode in [
        "size",
        "order",
        "key",
        "failure",
        "identity",
        "json",
        "array",
        "duplicate",
        "reserved",
    ] {
        let (s, editor) = setup(mode, "{}").await;
        s.user("u").await;
        s.finish("a", vec![]).await;
        let requests = editor.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let writes = s.writes.lock().unwrap();
        assert_eq!(writes[0].segment, requests[0].draft.segment, "{mode}");
        assert_eq!(writes[0].parts, requests[0].draft.parts, "{mode}");
    }
}

#[tokio::test(start_paused = true)]
async fn cancellation_invalidates_held_archive_and_never_starts_its_tool() {
    let (s, editor) = setup("hold", "{}").await;
    let first = s.user("one").await;
    s.finish("", vec![call("never")]).await;
    s.user("two").await;
    assert_eq!(s.count(), 1);
    assert!(s.writes.lock().unwrap().is_empty());
    s.session
        .cancel(Target::Input("one".into()), "cancel")
        .await;
    pump().await;
    assert_eq!(first.completed().await.status, "CANCELLED");
    assert!(!editor.requests.lock().unwrap()[0].live.active());
    assert_eq!(s.last().view.origin_id, "two");
    editor.held.notify_one();
    pump().await;
    assert!(s.writes.lock().unwrap().is_empty());
    assert!(s.calls.lock().unwrap().is_empty());
    s.finish("new", vec![]).await;
    assert_eq!(s.writes.lock().unwrap()[0].revision, 1);
}

#[tokio::test(start_paused = true)]
async fn archive_timeout_falls_back_but_round_timeout_never_publishes() {
    for round in [false, true] {
        let config = if round {
            r#"{"roundMs":20,"afterMs":30}"#
        } else {
            r#"{"roundMs":30,"afterMs":20}"#
        };
        let (s, editor) = setup("hold", config).await;
        let result = s.user("u").await;
        s.finish("raw", vec![]).await;
        advance(19).await;
        assert!(s.writes.lock().unwrap().is_empty());
        advance(1).await;
        assert_eq!(
            result.completed().await.status,
            if round { "FAILED" } else { "COMMITTED" }
        );
        editor.held.notify_one();
        pump().await;
        let writes = s.writes.lock().unwrap();
        assert_eq!(writes.len(), usize::from(!round));
        if !round {
            assert_eq!(writes[0].segment[1].content, "raw");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn interrupted_archive_blocks_next_user_until_publication() {
    let (s, editor) = setup("hold", r#"{"uaWaitMs":1}"#).await;
    s.user("a").await;
    s.chunk(1, "hi", false).await;
    s.user("b").await;
    advance(2).await;
    assert_eq!(editor.requests.lock().unwrap().len(), 1);
    assert_eq!(s.count(), 1);
    editor.held.notify_one();
    pump().await;
    assert_eq!(s.last().view.origin_id, "b");
    assert!(s.writes.lock().unwrap()[0].segment[1].incomplete);
    assert_eq!(s.completions.lock().unwrap()[0].kind, "INTERRUPTED");
}

#[tokio::test(start_paused = true)]
async fn released_archive_does_not_publish_into_a_new_generation() {
    let (mut s, editor) = setup("hold", "{}").await;
    s.user("u").await;
    s.finish("old", vec![]).await;
    s.session.release("close").await;
    s.session = s
        .agent
        .open_session(scope(), Attributes::new())
        .await
        .unwrap();
    s.user("u").await;
    s.finish("new", vec![]).await;
    editor.held.notify_one();
    pump().await;
    let requests = editor.requests.lock().unwrap();
    assert_ne!(requests[0].key.generation, requests[1].key.generation);
    assert!(!requests[0].live.active());
    let writes = s.writes.lock().unwrap();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].commit_id, requests[1].key.commit_id);
}

#[tokio::test(start_paused = true)]
async fn repair_reuses_approved_rows_and_only_resends_missing_fragments() {
    let (s, editor) = setup("repair", r#"{"retryMs":5}"#).await;
    s.user("u").await;
    s.finish("raw", vec![]).await;
    advance(6).await;
    assert_eq!(editor.requests.lock().unwrap().len(), 1);
    let writes = s.writes.lock().unwrap();
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[1].parts.len(), 1);
    assert_eq!(writes[1].parts["history/u"], "saved-U");
    assert_eq!(writes[1].commit_id, writes[0].commit_id);
    assert_eq!(writes[1].segment, writes[0].segment);
}
