use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use tokio::sync::oneshot;

struct Pending {
    session_id: String,
    agent_id: String,
    sender: oneshot::Sender<serde_json::Value>,
}

pub(crate) struct InteractionBroker {
    pending: Mutex<HashMap<String, Pending>>,
}

pub(crate) fn broker() -> &'static InteractionBroker {
    static BROKER: OnceLock<InteractionBroker> = OnceLock::new();
    BROKER.get_or_init(|| InteractionBroker {
        pending: Mutex::new(HashMap::new()),
    })
}

impl InteractionBroker {
    pub(crate) fn register(
        &self,
        request_id: String,
        session_id: String,
        agent_id: String,
    ) -> Result<oneshot::Receiver<serde_json::Value>, String> {
        let (sender, receiver) = oneshot::channel();
        let mut pending = self
            .pending
            .lock()
            .map_err(|_| "interaction broker lock poisoned")?;
        if pending.contains_key(&request_id) {
            return Err("interaction request id already exists".to_string());
        }
        pending.insert(
            request_id,
            Pending {
                session_id,
                agent_id,
                sender,
            },
        );
        Ok(receiver)
    }

    pub(crate) fn cancel(&self, request_id: &str) {
        if let Ok(mut pending) = self.pending.lock() {
            pending.remove(request_id);
        }
    }

    pub(crate) fn submit(
        &self,
        request_id: &str,
        session_id: &str,
        agent_id: Option<&str>,
        response: serde_json::Value,
    ) -> Result<(), String> {
        let mut pending_map = self
            .pending
            .lock()
            .map_err(|_| "interaction broker lock poisoned")?;
        let pending = pending_map
            .get(request_id)
            .ok_or_else(|| "interaction request not found or already resolved".to_string())?;
        if pending.session_id != session_id {
            return Err("interaction response session mismatch".to_string());
        }
        // Agent match is enforced only when both sides carry an agent id.
        // Tool-mediated waits (openjiuwen_tool_wait_for_user_input) register
        // with an empty agent id because the C++ tool site cannot know it,
        // while the reply always goes through the agent entry point.
        if let Some(agent_id) = agent_id {
            if !agent_id.is_empty() && !pending.agent_id.is_empty() && pending.agent_id != agent_id {
                return Err("interaction response agent mismatch".to_string());
            }
        }
        let pending = pending_map
            .remove(request_id)
            .ok_or_else(|| "interaction request not found or already resolved".to_string())?;
        pending
            .sender
            .send(response)
            .map_err(|_| "interaction waiter is no longer active".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn submit_delivers_to_the_registered_waiter() {
        let id = format!("test-submit-{}", std::process::id());
        // Tests share the process-global broker; unique ids keep them isolated.
        let broker = broker();
        let receiver = broker
            .register(id.clone(), "s1".to_string(), "a1".to_string())
            .unwrap();
        let response = serde_json::json!({"responseType": 0, "userInput": "yes"});
        broker
            .submit(&id, "s1", Some("a1"), response.clone())
            .unwrap();
        let received = futures::executor::block_on(receiver).unwrap();
        assert_eq!(received, response);
        // Resolving removes the entry, so a duplicate submit is rejected.
        assert!(broker.submit(&id, "s1", Some("a1"), response).is_err());
    }

    #[test]
    fn session_and_agent_mismatches_are_rejected_and_keep_the_waiter_alive() {
        let id = format!("test-mismatch-{}", std::process::id());
        let broker = broker();
        let _receiver = broker
            .register(id.clone(), "s1".to_string(), "a1".to_string())
            .unwrap();
        assert!(broker
            .submit(&id, "other-session", Some("a1"), serde_json::json!({}))
            .is_err());
        assert!(broker
            .submit(&id, "s1", Some("other-agent"), serde_json::json!({}))
            .is_err());
        // A mismatched reply must not consume the pending request.
        broker
            .submit(&id, "s1", Some("a1"), serde_json::json!({"ok": true}))
            .unwrap();
    }

    #[test]
    fn cancel_and_unknown_submit_are_rejected() {
        let broker = broker();
        assert!(broker
            .submit("never-registered", "s1", Some("a1"), serde_json::json!({}))
            .is_err());
        let id = format!("test-cancel-{}", std::process::id());
        let _receiver = broker
            .register(id.clone(), "s1".to_string(), "a1".to_string())
            .unwrap();
        broker.cancel(&id);
        assert!(broker
            .submit(&id, "s1", Some("a1"), serde_json::json!({}))
            .is_err());
    }
}
