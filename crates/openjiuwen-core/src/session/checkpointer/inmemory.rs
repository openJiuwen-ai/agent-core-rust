//! InMemoryCheckpointer — process-lifetime, no-persistence default.
//!
//! Mirrors Python `openjiuwen.core.session.checkpointer.inmemory.InMemoryCheckpointer`.
//! Snapshots live in a `HashMap<String, SessionSnapshot>` guarded by a `Mutex`.
//! When the process exits, all snapshots are lost — use a persistent impl
//! (`SqliteCheckpointer` / `JniKvStoreCheckpointer`) for restart-resilient
//! persistence.

use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;

use super::{Checkpointer, SessionSnapshot, WorkflowSnapshot};
use crate::common::exception::{BaseError, StatusCode, build_error};

/// Process-lifetime in-memory checkpointer.
///
/// Fine for tests and ephemeral sessions. Not suitable for restart-resume —
/// a process crash or restart loses everything.
pub struct InMemoryCheckpointer {
    snapshots: Mutex<HashMap<String, SessionSnapshot>>,
    workflow_snapshots: Mutex<HashMap<String, HashMap<String, WorkflowSnapshot>>>,
}

impl InMemoryCheckpointer {
    pub fn new() -> Self {
        Self {
            snapshots: Mutex::new(HashMap::new()),
            workflow_snapshots: Mutex::new(HashMap::new()),
        }
    }
}

impl Default for InMemoryCheckpointer {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Checkpointer for InMemoryCheckpointer {
    async fn save(&self, session_id: &str, snapshot: &SessionSnapshot) -> Result<(), BaseError> {
        let mut store = self.snapshots.lock().map_err(|e| {
            build_error(StatusCode::SessionError, format!("checkpointer save lock: {e}"))
        })?;
        store.insert(session_id.to_string(), snapshot.clone());
        log::debug!(
            "InMemoryCheckpointer.save: session={} messages={}",
            session_id,
            snapshot.messages.len()
        );
        Ok(())
    }

    async fn recover(&self, session_id: &str) -> Result<Option<SessionSnapshot>, BaseError> {
        let store = self.snapshots.lock().map_err(|e| {
            build_error(StatusCode::SessionError, format!("checkpointer recover lock: {e}"))
        })?;
        let snapshot = store.get(session_id).cloned();
        if let Some(ref s) = snapshot {
            log::debug!(
                "InMemoryCheckpointer.recover: session={} messages={}",
                session_id,
                s.messages.len()
            );
        } else {
            log::debug!("InMemoryCheckpointer.recover: session={} (no snapshot)", session_id);
        }
        Ok(snapshot)
    }

    async fn clear(&self, session_id: &str) -> Result<(), BaseError> {
        let mut store = self.snapshots.lock().map_err(|e| {
            build_error(StatusCode::SessionError, format!("checkpointer clear lock: {e}"))
        })?;
        store.remove(session_id);
        log::debug!("InMemoryCheckpointer.clear: session={}", session_id);
        Ok(())
    }

    async fn save_workflow(
        &self,
        session_id: &str,
        workflow_id: &str,
        snapshot: &WorkflowSnapshot,
    ) -> Result<(), BaseError> {
        let mut store = self.workflow_snapshots.lock().map_err(|e| {
            build_error(StatusCode::SessionError, format!("checkpointer save_workflow lock: {e}"))
        })?;
        store
            .entry(session_id.to_string())
            .or_default()
            .insert(workflow_id.to_string(), snapshot.clone());
        log::debug!(
            "InMemoryCheckpointer.save_workflow: session={} workflow={}",
            session_id,
            workflow_id
        );
        Ok(())
    }

    async fn recover_workflow(
        &self,
        session_id: &str,
        workflow_id: &str,
    ) -> Result<Option<WorkflowSnapshot>, BaseError> {
        let store = self.workflow_snapshots.lock().map_err(|e| {
            build_error(StatusCode::SessionError, format!("checkpointer recover_workflow lock: {e}"))
        })?;
        let snapshot = store
            .get(session_id)
            .and_then(|m| m.get(workflow_id))
            .cloned();
        if snapshot.is_some() {
            log::debug!(
                "InMemoryCheckpointer.recover_workflow: session={} workflow={}",
                session_id,
                workflow_id
            );
        } else {
            log::debug!(
                "InMemoryCheckpointer.recover_workflow: session={} workflow={} (no snapshot)",
                session_id,
                workflow_id
            );
        }
        Ok(snapshot)
    }

    async fn clear_workflow(
        &self,
        session_id: &str,
        workflow_id: &str,
    ) -> Result<(), BaseError> {
        let mut store = self.workflow_snapshots.lock().map_err(|e| {
            build_error(StatusCode::SessionError, format!("checkpointer clear_workflow lock: {e}"))
        })?;
        let removed = store
            .get_mut(session_id)
            .and_then(|m| m.remove(workflow_id));
        // Drop the session entry if it has no workflows left, to keep the map tidy.
        if store.get(session_id).map_or(true, |m| m.is_empty()) {
            store.remove(session_id);
        }
        if removed.is_some() {
            log::debug!(
                "InMemoryCheckpointer.clear_workflow: session={} workflow={}",
                session_id,
                workflow_id
            );
        }
        Ok(())
    }

    async fn session_exists(&self, session_id: &str) -> Result<bool, BaseError> {
        let agent = self.snapshots.lock().map_err(|e| {
            build_error(StatusCode::SessionError, format!("checkpointer session_exists lock: {e}"))
        })?;
        if agent.contains_key(session_id) {
            return Ok(true);
        }
        let wf = self.workflow_snapshots.lock().map_err(|e| {
            build_error(StatusCode::SessionError, format!("checkpointer session_exists lock: {e}"))
        })?;
        Ok(wf.contains_key(session_id) && !wf.get(session_id).map_or(true, |m| m.is_empty()))
    }

    async fn release(&self, session_id: &str) -> Result<(), BaseError> {
        // Clear the agent channel.
        self.clear(session_id).await?;
        // Clear ALL workflow snapshots for this session.
        let mut wf = self.workflow_snapshots.lock().map_err(|e| {
            build_error(StatusCode::SessionError, format!("checkpointer release lock: {e}"))
        })?;
        let removed_count = wf.remove(session_id).map(|m| m.len()).unwrap_or(0);
        log::debug!(
            "InMemoryCheckpointer.release: session={} workflows_cleared={}",
            session_id,
            removed_count
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foundation::llm::message::BaseMessage;

    fn sample_messages() -> Vec<BaseMessage> {
        vec![
            BaseMessage {
                role: "user".to_string(),
                content: serde_json::Value::String("hello".to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
            BaseMessage {
                role: "assistant".to_string(),
                content: serde_json::Value::String("hi there".to_string()),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            },
        ]
    }

    #[tokio::test]
    async fn workflow_save_recover_roundtrip() {
        let cp = InMemoryCheckpointer::new();
        let snap = WorkflowSnapshot::new(serde_json::json!({"step": 1, "vals": {"a": 1}}));
        cp.save_workflow("sess", "wf-1", &snap).await.unwrap();
        let recovered = cp
            .recover_workflow("sess", "wf-1")
            .await
            .unwrap()
            .expect("workflow snapshot should exist");
        assert_eq!(recovered.version, WorkflowSnapshot::VERSION);
        assert_eq!(recovered.state["step"], 1);
        assert!(recovered.updates.is_none());
    }

    #[tokio::test]
    async fn workflow_recover_missing_returns_none() {
        let cp = InMemoryCheckpointer::new();
        assert!(cp.recover_workflow("nope", "nope").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn workflow_clear_removes_snapshot() {
        let cp = InMemoryCheckpointer::new();
        let snap = WorkflowSnapshot::new(serde_json::json!({}));
        cp.save_workflow("sess", "wf-1", &snap).await.unwrap();
        assert!(cp.recover_workflow("sess", "wf-1").await.unwrap().is_some());
        cp.clear_workflow("sess", "wf-1").await.unwrap();
        assert!(cp.recover_workflow("sess", "wf-1").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn workflow_multiple_workflows_per_session_isolated() {
        let cp = InMemoryCheckpointer::new();
        cp.save_workflow("sess", "wf-a", &WorkflowSnapshot::new(serde_json::json!({"who": "a"})))
            .await
            .unwrap();
        cp.save_workflow("sess", "wf-b", &WorkflowSnapshot::new(serde_json::json!({"who": "b"})))
            .await
            .unwrap();
        assert_eq!(cp.recover_workflow("sess", "wf-a").await.unwrap().unwrap().state["who"], "a");
        assert_eq!(cp.recover_workflow("sess", "wf-b").await.unwrap().unwrap().state["who"], "b");
        // Clearing one leaves the other intact.
        cp.clear_workflow("sess", "wf-a").await.unwrap();
        assert!(cp.recover_workflow("sess", "wf-a").await.unwrap().is_none());
        assert!(cp.recover_workflow("sess", "wf-b").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn workflow_snapshot_deepcopy_isolation() {
        // Mutating the recovered snapshot must not affect the stored one
        // (Clone on serde_json::Value is a deep copy - no shared interior).
        let cp = InMemoryCheckpointer::new();
        let snap = WorkflowSnapshot::new(serde_json::json!({"nested": {"v": 1}}));
        cp.save_workflow("sess", "wf-1", &snap).await.unwrap();
        let mut r1 = cp.recover_workflow("sess", "wf-1").await.unwrap().unwrap();
        r1.state["nested"]["v"] = serde_json::json!(999);
        // Recover again - stored value must be unchanged.
        let r2 = cp.recover_workflow("sess", "wf-1").await.unwrap().unwrap();
        assert_eq!(r2.state["nested"]["v"], 1);
    }

    #[tokio::test]
    async fn session_exists_checks_both_channels() {
        let cp = InMemoryCheckpointer::new();
        assert!(!cp.session_exists("sess").await.unwrap());
        // Workflow-only entry counts as existence.
        cp.save_workflow("sess", "wf-1", &WorkflowSnapshot::new(serde_json::json!({})))
            .await
            .unwrap();
        assert!(cp.session_exists("sess").await.unwrap());
    }

    #[tokio::test]
    async fn release_clears_agent_and_all_workflows() {
        let cp = InMemoryCheckpointer::new();
        cp.save("sess", &SessionSnapshot::from_messages(&sample_messages()))
            .await
            .unwrap();
        cp.save_workflow("sess", "wf-1", &WorkflowSnapshot::new(serde_json::json!({})))
            .await
            .unwrap();
        cp.save_workflow("sess", "wf-2", &WorkflowSnapshot::new(serde_json::json!({})))
            .await
            .unwrap();
        assert!(cp.session_exists("sess").await.unwrap());
        cp.release("sess").await.unwrap();
        assert!(!cp.session_exists("sess").await.unwrap());
        assert!(cp.recover("sess").await.unwrap().is_none());
        assert!(cp.recover_workflow("sess", "wf-1").await.unwrap().is_none());
        assert!(cp.recover_workflow("sess", "wf-2").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn workflow_snapshot_serde_roundtrip() {
        let snap = WorkflowSnapshot::with_updates(
            serde_json::json!({"step": 2}),
            serde_json::json!({"pending": [1, 2]}),
        );
        let json = serde_json::to_string(&snap).unwrap();
        let back: WorkflowSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back.version, WorkflowSnapshot::VERSION);
        assert_eq!(back.state["step"], 2);
        assert_eq!(back.updates.unwrap()["pending"][1], 2);
    }

    #[tokio::test]
    async fn save_recover_roundtrip() {
        let cp = InMemoryCheckpointer::new();
        let msgs = sample_messages();
        let snap = SessionSnapshot::from_messages(&msgs);
        cp.save("s1", &snap).await.unwrap();
        let recovered = cp.recover("s1").await.unwrap().expect("snapshot should exist");
        assert_eq!(recovered.messages.len(), 2);
        assert_eq!(recovered.messages[0].role, "user");
        assert_eq!(recovered.messages[1].role, "assistant");
    }

    #[tokio::test]
    async fn recover_missing_returns_none() {
        let cp = InMemoryCheckpointer::new();
        let recovered = cp.recover("nonexistent").await.unwrap();
        assert!(recovered.is_none());
    }

    #[tokio::test]
    async fn clear_removes_snapshot() {
        let cp = InMemoryCheckpointer::new();
        let snap = SessionSnapshot::from_messages(&sample_messages());
        cp.save("s2", &snap).await.unwrap();
        assert!(cp.recover("s2").await.unwrap().is_some());
        cp.clear("s2").await.unwrap();
        assert!(cp.recover("s2").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn snapshot_version_is_set() {
        let snap = SessionSnapshot::from_messages(&sample_messages());
        assert_eq!(snap.version, SessionSnapshot::VERSION);
    }

    #[tokio::test]
    async fn snapshot_serde_roundtrip() {
        let snap = SessionSnapshot::from_messages(&sample_messages());
        let json = serde_json::to_string(&snap).unwrap();
        let back: SessionSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(back.messages.len(), 2);
        assert_eq!(back.version, SessionSnapshot::VERSION);
    }

    // ========================================================================
    // Stress tests (opt-in via #[ignore]; run with `cargo test -- --ignored`).
    //
    // These cover the concurrency/long-run paths that the roundtrip tests
    // above do not: many sessions saved concurrently against one shared
    // checkpointer (the Mutex must not deadlock / cross-contaminate), and
    // a long run of save→recover→append→save cycles on one session (the
    // growth pattern the ReAct loop produces across many turns).
    // ========================================================================

    /// Stress 1 — concurrent save/recover across many sessions on ONE
    /// shared checkpointer (mirrors the global-default usage: many
    /// sessions, one `Arc<dyn Checkpointer>`). Each task writes its own
    /// session and reads it back; asserts no cross-session bleed and the
    /// Mutex survives contention.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "stress: concurrent checkpointer"]
    async fn stress_concurrent_sessions_one_checkpointer() {
        let cp = std::sync::Arc::new(InMemoryCheckpointer::new());
        let n = 64;
        let mut handles = Vec::with_capacity(n);
        for i in 0..n {
            let cp = cp.clone();
            handles.push(tokio::spawn(async move {
                let id = format!("stress-s{}", i);
                let mut msgs = sample_messages();
                // Tag the user message so we can verify per-session isolation.
                msgs[0].content = serde_json::Value::String(format!("hello-{}", i));
                let snap = SessionSnapshot::from_messages(&msgs);
                cp.save(&id, &snap).await.unwrap();
                // Recover and verify the tag matches THIS session's index.
                let r = cp.recover(&id).await.unwrap().expect("snapshot must exist");
                let txt = r.messages[0].content.as_str().unwrap_or("");
                assert!(txt.contains(&format!("hello-{}", i)), "session {} bled into another: {}", i, txt);
            }));
        }
        for h in handles {
            h.await.unwrap();
        }
        // All 64 snapshots should be present and distinct.
        let mut present = 0;
        for i in 0..n {
            if cp.recover(&format!("stress-s{}", i)).await.unwrap().is_some() {
                present += 1;
            }
        }
        assert_eq!(present, n, "all {} sessions should persist", n);
    }

    /// Stress 2 — long run of save→recover→append→save on one session,
    /// mirroring the ReAct loop's per-turn writeback. After N rounds the
    /// recovered message count should equal 2 (initial) + N (appended).
    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    #[ignore = "stress: long-run checkpointer growth"]
    async fn stress_long_run_grow_one_session() {
        let cp = InMemoryCheckpointer::new();
        let id = "grow-session";
        cp.save(id, &SessionSnapshot::from_messages(&sample_messages()))
            .await
            .unwrap();

        let rounds = 200;
        for i in 0..rounds {
            // Recover, append, save — the ReAct loop's pattern.
            let mut r = cp.recover(id).await.unwrap().expect("must exist");
            r.messages.push(BaseMessage {
                role: "assistant".to_string(),
                content: serde_json::Value::String(format!("turn-{}", i)),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            });
            cp.save(id, &r).await.unwrap();
        }
        let final_snap = cp.recover(id).await.unwrap().expect("must exist");
        assert_eq!(
            final_snap.messages.len(),
            2 + rounds,
            "expected {} messages after {} rounds, got {}",
            2 + rounds,
            rounds,
            final_snap.messages.len()
        );
    }

    /// Stress 3 — clear on a missing session is a no-op (not an error).
    /// The ReAct loop may call clear on a fresh session; it must not throw.
    #[tokio::test]
    #[ignore = "stress: clear-missing idempotency"]
    async fn stress_clear_missing_is_noop() {
        let cp = InMemoryCheckpointer::new();
        // Repeatedly clear a session that was never saved — no error.
        for _ in 0..50 {
            cp.clear("never-existed").await.unwrap();
        }
    }
}
