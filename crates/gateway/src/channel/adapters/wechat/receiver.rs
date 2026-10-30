//! Long polling; commit the cursor only after durable Channel acceptance.
use super::*;
use crate::model::{Binding, Target, VerifiedMessage};
use serde_json::Value;
struct Incoming {
    user: String,
    id: String,
    text: String,
    context: Option<String>,
}
fn parse(v: &Value, bot: &str) -> Option<Incoming> {
    if v.get("message_type").and_then(Value::as_u64) != Some(1) {
        return None;
    }
    if v.get("message_state")
        .and_then(Value::as_u64)
        .is_some_and(|s| s != 2)
    {
        return None;
    }
    if field(v, "group_id").is_some()
        || field(v, "chat_type").is_some_and(|t| t != "p2p" && t != "private")
    {
        return None;
    }
    if field(v, "to_user_id").is_some_and(|id| id != bot) {
        return None;
    }
    let user = field(v, "from_user_id")?.to_owned();
    if user.len() > 512 {
        return None;
    }
    let items = v.get("item_list")?.as_array()?;
    let text = items
        .iter()
        .filter(|i| i.get("type").and_then(Value::as_u64) == Some(1))
        .filter_map(|i| i.get("text_item")?.get("text")?.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if text.trim().is_empty() || text.len() > 32768 {
        return None;
    }
    let native = v.get("message_id").and_then(|x| {
        x.as_str()
            .map(str::to_owned)
            .or_else(|| x.as_u64().map(|n| n.to_string()))
    });
    let id = hash(
        serde_json::to_string(&(
            bot,
            &user,
            native.unwrap_or_else(|| hash(v.to_string().as_bytes())),
        ))
        .ok()?
        .as_bytes(),
    );
    Some(Incoming {
        user,
        id,
        text,
        context: field(v, "context_token").map(str::to_owned),
    })
}
impl WechatAdapter {
    pub(super) async fn receive(
        &self,
        sink: Option<InboundSink>,
        pairing: Option<&WechatPairing>,
        stop: Cancellation,
        mut ready: Option<oneshot::Sender<()>>,
    ) -> Result<()> {
        self.status.send_replace(WechatStatus::Connecting);
        let mut delay = 1u64;
        loop {
            if stop.is_cancelled() {
                return Ok(());
            }
            let account = self.account()?;
            let cursor = self.state.read(|s| s.cursor.clone())?;
            let response = tokio::select! {biased; _=stop.cancelled()=>return Ok(()), r=self.client.poll(&account,&cursor,&self.config)=>r};
            let data = match response {
                Ok(data) => data,
                Err(client::ApiError::LoginRequired) => {
                    self.require_login()?;
                    return Err(Error::Denied("WeChat login expired; scan again".into()));
                }
                Err(_) => {
                    self.status.send_replace(WechatStatus::Reconnecting);
                    tokio::select! {biased; _=stop.cancelled()=>return Ok(()), _=tokio::time::sleep(Duration::from_secs(delay))=>{}}
                    delay = (delay * 2).min(30);
                    continue;
                }
            };
            let empty = Vec::new();
            let messages = match data.get("msgs") {
                None | Some(Value::Null) => &empty,
                Some(Value::Array(messages)) => messages,
                _ => return Err(Error::Invalid("invalid WeChat message array".into())),
            };
            if messages.len() > 256 {
                return Err(Error::Invalid("WeChat batch too large".into()));
            }
            let next = data
                .get("get_updates_buf")
                .and_then(Value::as_str)
                .filter(|s| s.len() <= 65536)
                .ok_or_else(|| Error::Invalid("WeChat poll response missing cursor".into()))?;
            let mut paired = false;
            for raw in messages {
                if stop.is_cancelled() {
                    return Ok(());
                }
                let Some(msg) = parse(raw, &account.bot_id) else {
                    continue;
                };
                if let Some(p) = pairing {
                    if paired || !p.matches(&msg.text) {
                        continue;
                    }
                    self.state.update(|s| {
                        if s.bindings
                            .get(&msg.user)
                            .is_some_and(|owner| owner != &p.owner)
                        {
                            return Err(Error::Denied(
                                "WeChat user already belongs to another owner".into(),
                            ));
                        }
                        s.bindings.insert(msg.user.clone(), p.owner.clone());
                        s.controls.insert(msg.id.clone());
                        Ok(())
                    })?;
                    paired = true;
                }
                if pairing.is_none() && self.state.read(|s| s.controls.contains(&msg.id))? {
                    continue;
                }
                let Some(owner) = self.state.read(|s| s.bindings.get(&msg.user).cloned())? else {
                    continue;
                };
                let fingerprint = hash(serde_json::to_string(&(&msg.user, &msg.text))?.as_bytes());
                self.state.update(|s| {
                    if let Some((_, prior)) = s.seen.iter().find(|(id, _)| id == &msg.id) {
                        if prior != &fingerprint {
                            return Err(Error::Conflict("WeChat event ID changed payload".into()));
                        }
                    } else {
                        if let Some(token) = &msg.context {
                            s.contexts.insert(
                                msg.user.clone(),
                                state::Context {
                                    token: token.clone(),
                                    updated_at: self.clock.now(),
                                    generation: msg.id.clone(),
                                    budget: self.config.messages_per_inbound,
                                    blocked: false,
                                },
                            );
                        }
                        s.seen.push_back((msg.id.clone(), fingerprint));
                        while s.seen.len() > 4096 {
                            s.seen.pop_front();
                        }
                    }
                    Ok(())
                })?;
                if let Some(sink) = &sink {
                    // Context is on disk before a worker can pick up this message.
                    // Disk errors propagate and retain the batch cursor. Explicit
                    // policy denials/invalid messages are consumed, not poison retries.
                    match sink.accept(VerifiedMessage {
                        event_id: msg.id,
                        binding: Binding {
                            owner,
                            target: Target {
                                instance_id: self.config.instance_id.clone(),
                                tenant_id: account.bot_id.clone(),
                                conversation_id: msg.user,
                                thread_id: None,
                            },
                        },
                        text: msg.text,
                    }) {
                        Ok(_) | Err(Error::Denied(_) | Error::Invalid(_) | Error::Conflict(_)) => {}
                        Err(e) => return Err(e),
                    }
                }
            }
            self.state.update(|s| {
                s.cursor = next.to_owned();
                Ok(())
            })?;
            delay = 1;
            self.status.send_replace(if pairing.is_some() {
                WechatStatus::AwaitingAuthorization
            } else {
                WechatStatus::Ready
            });
            if let Some(tx) = ready.take() {
                let _ = tx.send(());
            }
            if paired {
                self.status.send_replace(WechatStatus::Stopped);
                return Ok(());
            }
            // The server normally holds empty polls. Bound traffic even if it doesn't.
            tokio::select! {biased; _=stop.cancelled()=>return Ok(()), _=tokio::time::sleep(Duration::from_millis(200))=>{}}
        }
    }
}
