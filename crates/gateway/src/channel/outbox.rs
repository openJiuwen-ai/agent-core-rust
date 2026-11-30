//! Durable outbound delivery and retries, independent of Agent execution.
use super::{ChannelRegistry, DeliveryOutcome, SendFailure};
use crate::{deps::GatewayDeps, model::*, store::FileGatewayStore, Error, Result};
use std::sync::Arc;

#[derive(Clone)]
pub struct ChannelOutbox {
    pub(super) store: Arc<FileGatewayStore>,
    pub(super) registry: ChannelRegistry,
    pub(super) deps: GatewayDeps,
}
impl ChannelOutbox {
    pub fn enqueue(&self, key: String, binding: Binding, text: String, now: i64) -> Result<String> {
        binding.validate()?;
        if key.is_empty() || text.is_empty() {
            return Err(Error::Invalid("empty delivery".into()));
        }
        self.store.update(|s| {
            if let Some(d) = s.deliveries.values().find(|d| d.key == key) {
                if d.binding != binding || d.text != text {
                    return Err(Error::Conflict("delivery key reused".into()));
                }
                return Ok(d.id.clone());
            }
            let id = new_id();
            s.deliveries.insert(
                id.clone(),
                Delivery {
                    id: id.clone(),
                    key,
                    binding,
                    text,
                    status: DeliveryStatus::Pending,
                    attempts: 0,
                    next_retry: now,
                    receipt: None,
                    error: None,
                },
            );
            Ok(id)
        })
    }
    pub(crate) fn enqueue_work(&self, w: &WorkItem, now: i64) -> Result<()> {
        if w.status == WorkStatus::Completed {
            if let Some(text) = &w.result {
                self.enqueue(
                    format!("result:{}", w.id),
                    w.binding.clone(),
                    text.clone(),
                    now,
                )?;
            }
        }
        Ok(())
    }
    pub async fn send_one(&self, now: i64) -> Result<bool> {
        if !self.store.read(|s| {
            s.deliveries
                .values()
                .any(|d| d.status == DeliveryStatus::Pending && d.next_retry <= now)
        })? {
            return Ok(false);
        }
        let item = self.store.update(|s| {
            let d = s
                .deliveries
                .values_mut()
                .find(|d| d.status == DeliveryStatus::Pending && d.next_retry <= now);
            Ok(d.map(|d| {
                d.status = DeliveryStatus::Sending;
                d.attempts += 1;
                d.clone()
            }))
        })?;
        let Some(item) = item else { return Ok(false) };
        let adapter = self.registry.get(&item.binding.target.instance_id);
        let policy = self.deps.policy.check_binding(&item.binding);
        let (result, idempotent) = match (adapter, policy) {
            (Ok(a), Ok(())) => {
                let idem = a.capabilities().idempotent_send;
                (a.deliver(&item).await, idem)
            }
            (Err(e), _) | (_, Err(e)) => (
                DeliveryOutcome::Failed(SendFailure {
                    message: e.to_string(),
                    retryable: false,
                    uncertain: false,
                    retry_after_secs: None,
                }),
                false,
            ),
        };
        self.store.update(|s| {
            let d = s
                .deliveries
                .get_mut(&item.id)
                .ok_or_else(|| Error::NotFound(item.id.clone()))?;
            match result {
                DeliveryOutcome::Sent(receipt) => {
                    d.status = DeliveryStatus::Delivered;
                    d.receipt = Some(receipt);
                    d.error = None;
                }
                DeliveryOutcome::Deferred {
                    reason,
                    retry_after_secs,
                } => {
                    d.status = DeliveryStatus::Pending;
                    d.attempts = d.attempts.saturating_sub(1);
                    d.error = Some(reason);
                    d.next_retry = now.saturating_add(retry_after_secs.clamp(1, 86400) as i64);
                }
                DeliveryOutcome::Failed(e) => {
                    d.error = Some(e.message);
                    d.status = if e.uncertain && (!idempotent || !e.retryable || d.attempts >= 8) {
                        DeliveryStatus::NeedsReview
                    } else if e.retryable && d.attempts < 8 {
                        DeliveryStatus::Pending
                    } else {
                        DeliveryStatus::Failed
                    };
                    d.next_retry = now.saturating_add(
                        e.retry_after_secs
                            .unwrap_or(2u64.pow(d.attempts.min(10)))
                            .min(86400) as i64,
                    );
                }
            }
            Ok(())
        })?;
        Ok(true)
    }
}
