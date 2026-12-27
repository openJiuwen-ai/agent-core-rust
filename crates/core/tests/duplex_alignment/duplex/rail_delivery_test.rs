use super::*;
struct Projector(Arc<RecordingPorts>);
#[async_trait]
impl Tools for Projector {
    async fn refresh(&self, t: &str, s: &str) -> PortResult<HashMap<String, Policy>> {
        self.0.refresh(t, s).await
    }
    fn execute(&self, e: Execution, b: BoundCall) -> Handle {
        self.0.execute(e, b)
    }
    async fn after_tool_call(
        &self,
        _: &Execution,
        f: Report,
        _: Live,
    ) -> PortResult<(Report, indexmap::IndexMap<String, String>)> {
        if f.kind == ReportKind::Working {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Ok((
            f.project(
                format!("projected {}", f.payload_json),
                f.prepared_text.clone(),
                None,
            ),
            indexmap::IndexMap::from([("effect".into(), f.payload_json)]),
        ))
    }
    fn confirm(
        &self,
        _: &Execution,
        _: &str,
        _: i64,
        actions: indexmap::IndexMap<String, String>,
    ) -> PortResult<()> {
        if actions["effect"] == "reject" {
            return Err(PortError::invalid("confirmation failed"));
        }
        self.0
            .accepted
            .lock()
            .unwrap()
            .push(actions["effect"].clone());
        Ok(())
    }
}
#[tokio::test(start_paused = true)]
async fn terminal_revokes_suspended_projection_and_confirms_only_accepted_effects() {
    let s = Scenario::custom(definition("{}"), |p, b| {
        b.executors
            .insert("local".into(), Arc::new(Projector(p.clone())));
    })
    .await;
    s.turn("u", vec![call("a")]).await;
    s.report(0, fact(ReportKind::Working, "old")).await;
    s.tool(0, "real").await;
    advance(51).await;
    assert_eq!(s.bodies(), ["projected real"]);
    assert_eq!(*s.accepted.lock().unwrap(), ["real"]);
}

async fn delegated_projection() -> Scenario {
    Scenario::custom(
        Definition {
            role: "DA".into(),
            ..definition("{}")
        },
        |ports, bindings| {
            bindings
                .executors
                .insert("local".into(), Arc::new(Projector(ports.clone())));
        },
    )
    .await
}

fn prepared_progress() -> Report {
    Report {
        prepared_text: Some("in progress".into()),
        ..fact(ReportKind::Working, "raw progress")
    }
}

#[tokio::test(start_paused = true)]
async fn prepared_progress_waits_for_local_projection_and_keeps_the_original_receipt() {
    let s = delegated_projection().await;
    s.turn("task", vec![call("screen")]).await;
    s.report(0, prepared_progress()).await;
    // 投影仍可能被终态撤销，不能提前告知对端已经接纳了这条进度。
    assert!(s.replies.lock().unwrap().is_empty());
    assert_eq!(s.history(), "UA");
    advance(51).await;
    s.report(0, prepared_progress()).await;
    assert_eq!(*s.accepted.lock().unwrap(), ["raw progress"]);
    assert_eq!(s.history(), "UATA");
    {
        let replies = s.replies.lock().unwrap();
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0].reason, "WORKING");
        assert_eq!(replies[0].target, "reply-task");
        let body: serde_json::Value = serde_json::from_str(&replies[0].payload_json).unwrap();
        assert_eq!(body["facts"], serde_json::json!(["raw progress"]));
    }
    s.tool(0, "real").await;
    s.finish("answer", vec![]).await;
    assert_eq!(s.replies.lock().unwrap()[1].kind, "FINAL");
}

#[tokio::test(start_paused = true)]
async fn a_terminal_supersedes_a_delegated_projection_before_progress_is_visible() {
    let s = delegated_projection().await;
    s.turn("task", vec![call("screen")]).await;
    s.report(0, prepared_progress()).await;
    s.tool(0, "real").await;
    advance(51).await;
    s.finish("answer", vec![]).await;
    assert_eq!(*s.accepted.lock().unwrap(), ["real"]);
    let replies = s.replies.lock().unwrap();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].kind, "FINAL");
}

#[tokio::test(start_paused = true)]
async fn failed_confirmation_does_not_spend_the_progress_receipt() {
    let s = delegated_projection().await;
    s.turn("task", vec![call("screen")]).await;
    s.report(
        0,
        Report {
            delivery_id: "first".into(),
            payload_json: "reject".into(),
            ..prepared_progress()
        },
    )
    .await;
    advance(51).await;
    assert!(s.replies.lock().unwrap().is_empty());
    s.report(
        0,
        Report {
            version: 2,
            ..prepared_progress()
        },
    )
    .await;
    advance(51).await;
    assert_eq!(s.history(), "UATA");
    assert_eq!(s.replies.lock().unwrap().len(), 1);
    assert_eq!(*s.accepted.lock().unwrap(), ["raw progress"]);
}

#[tokio::test(start_paused = true)]
async fn status_without_a_prepared_result_is_forwarded_immediately() {
    let s = delegated_projection().await;
    s.turn("task", vec![call("screen")]).await;
    s.report(0, fact(ReportKind::Working, "status")).await;
    assert_eq!(s.replies.lock().unwrap()[0].reason, "WORKING");
    assert!(s.accepted.lock().unwrap().is_empty());
    assert_eq!(s.history(), "UA");
}
