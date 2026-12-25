//! 将会话提交的整段 U/A 或 T/A 写回宿主上下文，禁止模型分片和败选匹配器直接写历史。
use super::*;
use crate::duplexagent::schema::message_stamper as stamp;
use std::collections::BTreeMap;

const CANDIDATE_PREFIX: &str = "voice-candidate/";

pub(super) fn candidate_scope(mut scope: Scope, task: &str) -> Scope {
    scope.device_id = format!("{CANDIDATE_PREFIX}{task}");
    scope
}

pub(super) fn is_candidate(scope: &Scope) -> bool {
    scope.device_id.starts_with(CANDIDATE_PREFIX)
}

// 候选输入只读已经发布的宿主历史。采用 Context 默认的内存确认，绝不保存到宿主。
pub(super) struct Candidate {
    session_id: String,
    ports: Arc<Ports>,
}
impl Candidate {
    pub(super) fn new(scope: &Scope, ports: Arc<Ports>) -> Self {
        Self {
            session_id: scope.session_id.clone(),
            ports,
        }
    }
}
#[async_trait]
impl Context for Candidate {
    async fn load(&self, _minimum: u64) -> PortResult<Snapshot> {
        let owner = self.ports.owner()?;
        let ctx = concurrent::get_context(&owner.context_engine(), &self.session_id)
            .await
            .ok_or_else(|| PortError::invalid("voice session context missing"))?;
        Ok(snapshot(&ctx))
    }
}

struct Commit {
    host: Arc<TaskScopedAgentSessionApi>,
    messages: Vec<BaseMessage>,
    staged: Option<ModelContext>,
}
pub(super) struct History {
    scope: Scope,
    ports: Arc<Ports>,
    pending: Mutex<BTreeMap<u64, Commit>>,
    saved: tokio::sync::Mutex<u64>,
    closed: AtomicBool,
}
impl History {
    pub(super) fn new(scope: Scope, ports: Arc<Ports>) -> Self {
        Self {
            scope,
            ports,
            pending: Mutex::default(),
            saved: tokio::sync::Mutex::new(0),
            closed: AtomicBool::new(false),
        }
    }
}

fn snapshot(context: &ModelContext) -> Snapshot {
    let rows = context
        .get_messages()
        .iter()
        .enumerate()
        .filter_map(|(i, row)| restored(i, row))
        .collect::<Vec<_>>();
    Snapshot {
        history: rows.into(),
        ..Default::default()
    }
}

fn restored(index: usize, base: &BaseMessage) -> Option<Message> {
    let id = format!("restored/{index}");
    let mut message = Message::user(&id, text(&base.content));
    message.role = match base.role.as_str() {
        "user" => "U",
        "assistant" => {
            message.calls = plan(base.tool_calls.clone().unwrap_or_default());
            "A"
        }
        "tool" => {
            message.call_id = Some(base.tool_call_id.clone()?);
            message.delivery_id = Some(id);
            "T"
        }
        _ => return None,
    }
    .into();
    message.metadata_json = serde_json::to_string(base).ok()?;
    Some(message)
}
fn base(row: &Message, history: &[Message]) -> BaseMessage {
    if let Ok(base) = serde_json::from_str::<BaseMessage>(&row.metadata_json) {
        return base;
    }
    let name = row.call_id.as_ref().and_then(|id| {
        history
            .iter()
            .rev()
            .flat_map(|m| &m.calls)
            .find(|c| &c.call_id == id)
            .map(|c| c.name.clone())
    });
    BaseMessage {
        role: match row.role.as_str() {
            "U" => "user",
            "T" => "tool",
            _ => "assistant",
        }
        .into(),
        content: if row.role == "T" {
            Value::String(
                serde_json::from_str::<String>(&row.content)
                    .unwrap_or_else(|_| row.content.clone()),
            )
        } else {
            Value::String(row.content.clone())
        },
        name,
        tool_call_id: row.call_id.clone(),
        tool_calls: (!row.calls.is_empty()).then(|| row.calls.iter().map(host_call).collect()),
        reasoning_content: None,
        metadata: None,
    }
}

// 后台任务可能在会话提交与下一轮取窗口之间修复占位结果。仅在调用与轮次均匹配时采纳，
// 防止旧快照覆盖完成状态，也防止模型复用调用 ID 时把结果写入另一轮。
fn merge_shared_updates(local: &mut ModelContext, shared: &ModelContext) {
    use crate::duplexagent::react::late_tool_result_merge_rail::is_pending_tool_result;
    use crate::duplexagent::schema::message_metadata_keys::MessageMetadataKeys;

    fn identity(row: &BaseMessage) -> Option<(&str, Option<&str>, Option<&str>)> {
        if row.role != "tool" {
            return None;
        }
        let id = row
            .tool_call_id
            .as_deref()
            .filter(|id| !id.trim().is_empty())?;
        let value = |key: &str| row.metadata.as_ref()?.get(key)?.as_str();
        Some((
            id,
            value(MessageMetadataKeys::TASK_REF_KEY),
            value(MessageMetadataKeys::UATA_TAG_KEY),
        ))
    }

    let rows = local.get_messages();
    let mut updated = None;
    for (index, row) in rows
        .iter()
        .enumerate()
        .filter(|(_, row)| is_pending_tool_result(row))
    {
        let Some(key) = identity(row) else { continue };
        if rows
            .iter()
            .filter(|m| identity(m) == Some(key))
            .nth(1)
            .is_some()
        {
            continue;
        }
        let mut matches = shared
            .get_messages()
            .iter()
            .filter(|m| identity(m) == Some(key));
        let Some(done) = matches.next() else { continue };
        if matches.next().is_some() || is_pending_tool_result(done) {
            continue;
        }
        updated.get_or_insert_with(|| rows.to_vec())[index] = done.clone();
    }
    if let Some(messages) = updated {
        local.set_messages(messages);
    }
    history::merge_remote_progress_from_shared(local, shared);
}

pub(super) async fn current(owner: &DuplexReActAgent, turn: &Turn) -> PortResult<ModelContext> {
    concurrent::get_context(&owner.context_engine(), &turn.task.session_id)
        .await
        .ok_or_else(|| PortError::invalid("session context missing"))
}

pub(super) async fn window(
    owner: &DuplexReActAgent,
    turn: &Turn,
    input: &RoundInput,
) -> PortResult<ModelContext> {
    let shared = current(owner, turn).await?;
    let mut ctx = shared.clone();
    let mut messages: Vec<_> = ctx
        .get_messages()
        .iter()
        .filter(|m| m.role == "system")
        .cloned()
        .collect();
    let history = &input.view.history;
    messages.extend(history.iter().chain(&input.input).map(|m| base(m, history)));
    ctx.set_messages(messages);
    merge_shared_updates(&mut ctx, &shared);
    Ok(ctx)
}

#[async_trait]
impl Context for History {
    async fn load(&self, _minimum: u64) -> PortResult<Snapshot> {
        let owner = self.ports.owner()?;
        let host = lock(&self.ports.active)
            .inputs
            .values()
            .find(|turn| turn.task.session_id == self.scope.session_id)
            .map(|t| t.host.clone())
            .ok_or_else(|| PortError::invalid("host session released"))?;
        let config = owner.runtime_config();
        let engine = owner.context_engine();
        let mut pool = engine.lock().await;
        let specs = if config.context_processors().is_empty() {
            config.react_config().context_processors.clone()
        } else {
            config.context_processors().to_vec()
        };
        if !specs.is_empty() {
            pool.set_processor_specs(specs);
        }
        let mut context = history::resolve_shared_model_context(&mut pool, host.get_inner());
        drop(pool);
        let initial = config.history_messages();
        history::seed_initial_react_context(
            config,
            host.get_inner(),
            &mut context,
            (!initial.is_empty()).then(|| initial.to_vec()),
        )
        .await;
        let mut pool = engine.lock().await;
        if let Some(shared) = pool.get_context(&self.scope.session_id) {
            merge_shared_updates(&mut context, shared);
        }
        let rows = snapshot(&context);
        pool.update_context(&self.scope.session_id, context);
        Ok(rows)
    }

    fn process(&self, write: &Write, origin: &View) -> PortResult<Vec<Message>> {
        let turn = self.ports.turn(origin)?;
        let mut segment = write.segment.clone();
        let revision = i32::try_from(write.revision).unwrap_or(i32::MAX);
        let mut messages = Vec::with_capacity(segment.len());
        for row in &segment {
            let message = base(row, &origin.history);
            let stamped = match (origin.source.as_str(), row.role.as_str()) {
                ("U", "U") => stamp::stamp_user(&row.content, turn.id(), revision),
                ("U", "A") => stamp::stamp_assistant(&message, turn.id(), revision),
                _ => message,
            };
            messages.push(stamped);
        }
        if origin.source == "T" {
            messages = stamp::stamp_list(&messages, turn.id(), revision);
        }
        for (row, message) in segment.iter_mut().zip(&messages) {
            row.metadata_json = serde_json::to_string(message)
                .map_err(|_| PortError::invalid("invalid message metadata"))?;
        }
        if let Some(plan) = segment.last().filter(|row| !row.calls.is_empty()) {
            if turn.voice.is_some() {
                turn.voice_plan
                    .get_or_init(|| plan.calls.iter().map(host_call).collect());
            }
            lock(&self.ports.active)
                .groups
                .insert(write.commit_id.clone(), Arc::downgrade(&turn));
        }
        lock(&self.pending).insert(
            write.revision,
            Commit {
                host: turn.host.clone(),
                messages,
                staged: None,
            },
        );
        Ok(segment)
    }

    async fn persist(&self, write: &Write) -> PortResult<Receipts> {
        let owner = self.ports.owner()?;
        let engine = owner.context_engine();
        let key = &self.scope.session_id;
        // 异步持久化可能乱序到达。按会话版本推进，较晚的写入同时完成已排队的前序段。
        let mut saved = self.saved.lock().await;
        while *saved < write.revision {
            let next = *saved + 1;
            let (host, staged, messages) = lock(&self.pending)
                .get(&next)
                .map(|v| (v.host.clone(), v.staged.clone(), v.messages.clone()))
                .ok_or_else(|| PortError::invalid("missing committed messages"))?;
            let mut context = if let Some(context) = staged {
                context
            } else {
                let mut context = concurrent::get_context(&engine, key)
                    .await
                    .ok_or_else(|| PortError::invalid("session context missing"))?;
                context.add_messages(messages).await;
                // 保存超时或失败时重试同一版，避免重复运行有状态的上下文处理器。
                if let Some(commit) = lock(&self.pending).get_mut(&next) {
                    commit.staged = Some(context.clone());
                }
                context
            };
            let cp = host.get_inner().get_inner().checkpointer_handle();
            let valid = concurrent::save_contexts(
                &engine,
                cp.as_ref(),
                key,
                &mut context,
                || !self.closed.load(Ordering::Acquire),
                merge_shared_updates,
            )
            .await
            .map_err(|e| PortError::invalid(e.message()))?;
            if !valid {
                return Err(PortError::invalid("session released"));
            }
            *saved = next;
            lock(&self.pending).remove(&next);
        }
        Ok(write
            .parts
            .keys()
            .map(|k| (k.clone(), Receipt::applied(k, write.revision)))
            .collect())
    }

    async fn close(&self) {
        self.closed.store(true, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(turn: &str, content: &str) -> BaseMessage {
        let tool = BaseMessage {
            role: "tool".to_owned(),
            content: Value::String(content.to_owned()),
            tool_call_id: Some("reused".into()),
            name: Some("lookup".into()),
            tool_calls: None,
            metadata: None,
            reasoning_content: None,
        };
        stamp::stamp_list(&[tool], turn, 2).remove(0)
    }

    #[test]
    fn late_update_only_replaces_the_unique_matching_pending_result() {
        let pending = r#"{"status":"accepted"}"#;
        let first = result("first", pending);
        let second = result("second", pending);
        let completed = result("complete", "known");
        let mut local = ModelContext::new("session", 50);
        local.set_messages(vec![first.clone(), second.clone(), completed.clone()]);
        let done = result("first", "final");
        let mut shared = ModelContext::new("session", 50);
        shared.set_messages(vec![done.clone(), result("complete", "conflicting")]);
        merge_shared_updates(&mut local, &shared);
        assert_eq!(
            local.get_messages(),
            &[done.clone(), second.clone(), completed.clone()]
        );
        shared.set_messages(vec![
            first,
            result("second", "ambiguous"),
            result("second", "duplicated"),
        ]);
        merge_shared_updates(&mut local, &shared);
        assert_eq!(local.get_messages(), &[done, second, completed]);
    }
}
