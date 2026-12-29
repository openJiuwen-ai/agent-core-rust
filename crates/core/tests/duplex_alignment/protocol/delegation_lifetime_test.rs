use super::*;
use ReportKind::*;
const AFFINITY: &str = "x-jiuwen-a2a-affinity-key";

#[derive(Default)]
struct Pinned {
    entered: Notify,
    resume: Notify,
    requests: Mutex<Vec<RpcRequest>>,
    released: Mutex<Vec<String>>,
    reject: bool,
}

#[async_trait]
impl RpcTransport for Pinned {
    async fn exchange(
        &self,
        req: RpcRequest,
        frames: &mut RpcFrames<'_>,
    ) -> RpcResult<Option<String>> {
        frames.sent();
        let cancel = req.method == "CancelTask";
        let first = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(req);
            requests.len() == 1
        };
        if cancel {
            if !self.reject {
                return Err(RpcFailure::new("control lost", SendEvidence::Unknown, true));
            }
            frames.accept(json!({"id":"task","status":{"state":"TASK_STATE_REJECTED"}}))?;
            return Ok(None);
        }
        if first {
            frames
                .accept(json!({"task":{"id":"task","status":{"state":"TASK_STATE_SUBMITTED"}}}))?;
            self.entered.notify_one();
            self.resume.notified().await;
        }
        let revision = if first { 77 } else { 2 };
        frames.accept(json!({"task":{"id":"task","status":{"state":"TASK_STATE_COMPLETED","message":{"metadata":{"revision":revision},"parts":[{"text":"answer"}]}}}}))?;
        Ok(None)
    }
}
fn pinned(wire: Arc<Pinned>) -> A2aCallAdapter {
    A2aCallAdapter::new(
        HashMap::new(),
        |e| {
            let target = if e.call.call_id == "old" {
                "/first"
            } else {
                "/next"
            };
            Ok(A2aRoute::new(
                "nav",
                address().join(target).unwrap(),
                json!({}),
                "go",
            ))
        },
        wire.clone(),
    )
    .with_group_release(move |key| wire.released.lock().unwrap().push(key.to_string()))
}

#[tokio::test]
async fn overlapping_calls_pin_a_single_instance_but_retired_calls_cannot_advance_new_watermark() {
    for retire in [false, true] {
        let wire = Arc::new(Pinned::default());
        let adapter = pinned(wire.clone());
        let (facts, sink) = sink();
        let old = adapter.execute(execution("old"), sink.clone());
        timeout(Duration::from_secs(1), wire.entered.notified())
            .await
            .unwrap();
        if retire {
            adapter.release(&execution("old").scope);
        }
        done(adapter.execute(execution("new"), sink.clone())).await;
        assert_eq!(wire.released.lock().unwrap().len(), usize::from(retire));
        wire.resume.notify_one();
        done(old).await;
        done(adapter.execute(execution("later"), sink)).await;
        assert_eq!(kinds(&facts).iter().filter(|k| **k == Completed).count(), 3);
        let requests = wire.requests.lock().unwrap();
        assert_eq!(requests[0].address.path(), "/first");
        assert_eq!(
            requests[1].address.path(),
            if retire { "/next" } else { "/first" }
        );
        assert_eq!(
            requests[0].headers[AFFINITY] == requests[1].headers[AFFINITY],
            !retire
        );
        assert_eq!(
            requests[2].params["message"]["metadata"]["minRevision"],
            if retire { 2 } else { 77 }
        );
        assert_eq!(
            wire.released.lock().unwrap().len(),
            if retire { 3 } else { 2 }
        );
    }
}

#[tokio::test]
async fn cancellation_uncertain_or_rejected_waits_for_original_terminal() {
    for reject in [false, true] {
        let wire = Arc::new(Pinned {
            reject,
            ..Pinned::default()
        });
        let adapter = pinned(wire.clone());
        let (facts, sink) = sink();
        let observed = Arc::new(Notify::new());
        let marker = observed.clone();
        let handle = adapter.execute(
            execution("old"),
            BoundCall::new(move |fact| {
                let ack = fact.payload_json.contains("cancelStatus");
                let receipt = sink.report(fact);
                if ack {
                    marker.notify_one();
                }
                receipt
            }),
        );
        timeout(Duration::from_secs(1), wire.entered.notified())
            .await
            .unwrap();
        handle.cancel("quit");
        handle.cancel("duplicate");
        timeout(Duration::from_secs(1), observed.notified())
            .await
            .unwrap();
        assert!(wire.released.lock().unwrap().is_empty());
        assert_eq!(last(&facts).kind, Control);
        assert!(!last(&facts).answerable);
        let outcome = if reject { "REJECTED" } else { "UNKNOWN" };
        assert!(last(&facts).payload_json.contains(outcome));
        wire.resume.notify_one();
        assert_eq!(done(handle).await.reason, format!("CANCEL_{outcome}"));
        assert_eq!(last(&facts).kind, Completed);
        assert_eq!(
            facts
                .lock()
                .unwrap()
                .iter()
                .filter(|r| r.answerable)
                .count(),
            1
        );
        let requests = wire.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].headers[AFFINITY], requests[1].headers[AFFINITY]);
        assert_eq!(
            wire.released.lock().unwrap().as_slice(),
            [requests[0].headers[AFFINITY].clone()]
        );
    }
}

#[tokio::test]
async fn releasing_a_stream_cannot_publish_its_late_revision_to_a_reopened_tool_scope() {
    let wire = Arc::new(Pinned::default());
    let release = wire.clone();
    let remote = RemoteAgent::new(wire.clone())
        .with_group_release(move |key| release.released.lock().unwrap().push(key.to_owned()));
    let adapter = A2aCallAdapter::with_remote_agent(
        HashMap::new(),
        |_| Ok(A2aRoute::new("nav", address(), json!({}), "go")),
        remote.clone(),
    );
    let received = Arc::new(Mutex::new(Vec::new()));
    let seen = received.clone();
    let first = execution("old");
    let message = RemoteMessage::new("nav", "https://example.invalid/first", "go").unwrap();
    let handle = remote.stream(RemoteCall::from(&first), message, move |event| {
        seen.lock().unwrap().push(event.kind())
    });
    timeout(Duration::from_secs(2), wire.entered.notified())
        .await
        .unwrap();
    remote.release(&first.scope);
    let (_, sink) = sink();
    done(adapter.execute(execution("new"), sink.clone())).await;
    wire.resume.notify_one();
    done(handle).await;
    done(adapter.execute(execution("later"), sink)).await;
    assert_eq!(*received.lock().unwrap(), [Completed]);
    let requests = wire.requests.lock().unwrap();
    assert_ne!(requests[0].headers[AFFINITY], requests[1].headers[AFFINITY]);
    assert_eq!(requests[2].params["message"]["metadata"]["minRevision"], 2);
    assert_eq!(wire.released.lock().unwrap().len(), 3);
}
