//! Conditional delivery, bounded splitting and durable per-part progress.
use super::*;
fn failure(message: impl Into<String>, retryable: bool, uncertain: bool) -> DeliveryOutcome {
    DeliveryOutcome::Failed(SendFailure {
        message: message.into(),
        retryable,
        uncertain,
        retry_after_secs: None,
    })
}
fn defer(reason: &str) -> DeliveryOutcome {
    DeliveryOutcome::Deferred {
        reason: format!("WaitingForContext: {reason}"),
        retry_after_secs: 30,
    }
}
impl WechatAdapter {
    pub(super) async fn send_delivery(&self, d: &Delivery) -> DeliveryOutcome {
        let _guard = self.send_lock.lock().await;
        match self.send_inner(d).await {
            Ok(outcome) => outcome,
            Err(_) => failure(
                "WeChat state persistence failed; inspect delivery before retry",
                false,
                true,
            ),
        }
    }
    async fn send_inner(&self, d: &Delivery) -> Result<DeliveryOutcome> {
        let account = self.state.read(|s| s.account.clone())?;
        let Some(account) = account else {
            return Ok(defer("login required"));
        };
        let user = &d.binding.target.conversation_id;
        if d.binding.target.instance_id != self.config.instance_id
            || d.binding.target.tenant_id != account.bot_id
            || d.binding.target.thread_id.is_some()
            || self
                .state
                .read(|s| s.bindings.get(user) != Some(&d.binding.owner))?
        {
            return Ok(failure(
                "WeChat target is not authorized for this account/owner",
                false,
                false,
            ));
        }
        if d.text.trim().is_empty() || d.text.len() > 32768 {
            return Ok(failure("WeChat text must be 1..32768 bytes", false, false));
        }
        let fingerprint = hash(serde_json::to_vec(&(&d.binding, &d.text))?.as_slice());
        let now = self.clock.now();
        let progress = self.state.update(|s| {
            let p = s
                .deliveries
                .entry(d.id.clone())
                .or_insert_with(|| state::Progress {
                    fingerprint: fingerprint.clone(),
                    expires_at: now.saturating_add(self.config.delivery_ttl_secs as i64),
                    ..Default::default()
                });
            if p.fingerprint != fingerprint {
                return Err(Error::Conflict("WeChat delivery ID changed payload".into()));
            }
            Ok(p.clone())
        })?;
        if progress.complete {
            return Ok(DeliveryOutcome::Sent(format!("wechat:accepted:{}", d.id)));
        }
        if progress.in_flight {
            return Ok(failure(
                "WeChat previous send outcome unknown; operator review required",
                false,
                true,
            ));
        }
        if progress.expires_at <= now {
            return Ok(failure(
                "WeChat queued result expired before delivery completed",
                false,
                false,
            ));
        }
        let chars: Vec<char> = d.text.chars().collect();
        let parts: Vec<String> = chars.chunks(2000).map(|s| s.iter().collect()).collect();
        for (index, text) in parts.iter().enumerate().skip(progress.offset) {
            if self.clock.now() >= progress.expires_at {
                return Ok(failure(
                    "WeChat queued result expired during delivery",
                    false,
                    false,
                ));
            }
            if self.state.read(|s| s.login_required)? {
                return Ok(defer("login required"));
            }
            let context = self.state.read(|s| s.contexts.get(user).cloned())?;
            let Some(context) = context else {
                return Ok(defer("user must send a message first"));
            };
            if context.blocked
                || context.budget == 0
                || self.clock.now().saturating_sub(context.updated_at)
                    > self.config.context_max_age_secs as i64
            {
                return Ok(defer("new user message required to refresh context/quota"));
            }
            self.state.update(|s| {
                s.deliveries
                    .get_mut(&d.id)
                    .expect("progress exists")
                    .in_flight = true;
                Ok(())
            })?;
            let result = self
                .client
                .send(
                    &account,
                    user,
                    &context.token,
                    &format!("{}-{index}", d.id),
                    text,
                )
                .await;
            match result {
                Ok(()) => {
                    self.state.update(|s| {
                        let p = s.deliveries.get_mut(&d.id).expect("progress exists");
                        p.offset = index + 1;
                        p.in_flight = false;
                        p.complete = index + 1 == parts.len();
                        if let Some(c) = s.contexts.get_mut(user) {
                            // Conservatively charge the current budget even if an
                            // inbound refreshed it while this send was in flight.
                            c.budget = c.budget.saturating_sub(1);
                        }
                        Ok(())
                    })?;
                }
                Err(e) => {
                    let uncertain = matches!(
                        e,
                        client::ApiError::Transport {
                            uncertain: true,
                            ..
                        }
                    );
                    if !uncertain {
                        self.state.update(|s| {
                            s.deliveries
                                .get_mut(&d.id)
                                .expect("progress exists")
                                .in_flight = false;
                            if matches!(e, client::ApiError::Busy | client::ApiError::Rejected) {
                                if let Some(c) = s.contexts.get_mut(user) {
                                    if c.token == context.token
                                        && c.generation == context.generation
                                    {
                                        c.blocked = true;
                                    }
                                }
                            }
                            Ok(())
                        })?;
                    }
                    return Ok(match e {
                        client::ApiError::LoginRequired => {
                            self.require_login()?;
                            defer("login required")
                        }
                        client::ApiError::Busy | client::ApiError::Rejected => {
                            defer("platform rejected context or quota; new user message required")
                        }
                        client::ApiError::Transport { uncertain, phase } => failure(
                            format!("WeChat send failed: {phase}"),
                            !uncertain,
                            uncertain,
                        ),
                    });
                }
            }
            if index + 1 < parts.len() {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
        // iLink response has no guaranteed server message ID. This is an acceptance
        // marker, not evidence of client read, nor a claim of server idempotency.
        Ok(DeliveryOutcome::Sent(format!("wechat:accepted:{}", d.id)))
    }
}
