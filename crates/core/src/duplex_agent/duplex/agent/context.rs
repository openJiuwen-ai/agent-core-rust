//! 只有已接受的输入才写入历史。音频判定读取正式会话最近一次提交的快照。
use super::*;

pub(super) struct History {
    writer: Option<Arc<checkpoint::Writer>>,
    ports: Arc<Ports>,
}

impl History {
    pub(super) fn new(scope: &Scope, ports: Arc<Ports>) -> Self {
        Self {
            writer: if !ports.config.session_checkpoint {
                None
            } else {
                ports.checkpoints.get(&scope.session_id)
            },
            ports,
        }
    }
}

#[async_trait]
impl Context for History {
    async fn load(&self, minimum: u64) -> PortResult<Snapshot> {
        match &self.writer {
            Some(writer) => writer.load(minimum).await,
            None if self.ports.config.session_checkpoint => {
                Err(PortError::invalid("missing duplex checkpoint binding"))
            }
            None => Ok(Snapshot::default()),
        }
    }

    fn process(&self, write: &Write, origin: &View) -> PortResult<Vec<Message>> {
        if let Some(writer) = &self.writer {
            writer.publish(write)?;
        }
        if let Some(plan) = write.segment.last().filter(|row| !row.calls.is_empty()) {
            let turn = self.ports.turn(origin)?;
            if turn.voice.is_some() {
                turn.voice_plan
                    .get_or_init(|| plan.calls.iter().map(host_call).collect());
            }
            lock(&self.ports.active)
                .groups
                .insert(write.commit_id.clone(), Arc::downgrade(&turn));
        }
        Ok(write.segment.clone())
    }

    async fn persist(&self, write: &Write) -> PortResult<Receipts> {
        match &self.writer {
            Some(writer) => writer.persist(write).await,
            None => MemoryContext.persist(write).await,
        }
    }

    async fn lookup(&self, commit: &str) -> PortResult<Receipts> {
        match &self.writer {
            Some(writer) => writer.lookup(commit).await,
            None => MemoryContext.lookup(commit).await,
        }
    }
}

#[async_trait]
impl Hooks for Ports {
    async fn before_round(
        &self,
        mut view: View,
        _budget: Duration,
        _live: Live,
    ) -> PortResult<View> {
        // 会话已判定上一轮仍在等短工具回执。由引擎在冻结时添加前缀，保留宿主原始输入。
        if view.source == "U"
            && view
                .environment
                .get("awaitingToolAnswer")
                .is_some_and(|v| v == "true")
        {
            let turn = self.turn(&view)?;
            if turn.observer.is_some() && turn.voice.is_none() {
                view.environment
                    .insert("annotateInterrupt".into(), "true".into());
            }
        }
        Ok(view)
    }
}

#[async_trait]
impl Matcher for Ports {
    async fn match_input(&self, input: RoundInput) -> PortResult<Match> {
        let turn = self.turn(&input.view)?;
        let Some(voice) = &turn.voice else {
            return Ok(Match::Miss);
        };
        let answer = if input.view.source == "T" {
            let batch = voice_messages(&input.input, &input.view.history);
            voice::tool_answer(voice, &batch).map(|text| Answer {
                silent: text.is_empty(),
                text,
                ..Default::default()
            })
        } else {
            turn.accepted.get().cloned()
        };
        match answer {
            Some(answer) => Ok(Match::Hit {
                answer,
                covered_ids: input.input.iter().map(|row| row.id.clone()).collect(),
            }),
            None => Ok(Match::Miss),
        }
    }
}

/// 原始工具回执保留 JSON 字符串的引号，只有投影到模型时才对其解码。
pub(super) fn raw_message(row: &Message) -> BaseMessage {
    BaseMessage {
        role: match row.role.as_str() {
            "U" => "user",
            "T" => "tool",
            _ => "assistant",
        }
        .into(),
        content: Value::String(row.content.clone()),
        name: None,
        tool_call_id: row.call_id.clone(),
        tool_calls: (!row.calls.is_empty()).then(|| row.calls.iter().map(host_call).collect()),
        reasoning_content: None,
        metadata: None,
    }
}

// 同一快照只建一次调用名索引。历史越长，越不能为每条工具结果从头查找调用。
fn project(history: &[Message]) -> impl Fn(&Message) -> BaseMessage + '_ {
    let names: HashMap<_, _> = history
        .iter()
        .flat_map(|row| &row.calls)
        .map(|call| (&call.call_id, &call.name))
        .collect();
    move |row| {
        let mut message = raw_message(row);
        message.name = row
            .call_id
            .as_ref()
            .and_then(|id| names.get(id).copied().cloned());
        if row.role == "T" {
            if let Ok(text) = serde_json::from_str::<String>(&row.content) {
                message.content = Value::String(text);
            }
        }
        message
    }
}

/// 只投影真实的语音输入。进度占位保留在会话中，不能当成已完成动作交给模板。
pub(super) fn voice_messages(rows: &[Message], history: &[Message]) -> Vec<BaseMessage> {
    rows.iter()
        .filter(|row| !row.progress)
        .map(project(history))
        .collect()
}

/// 只把尚未回答的同一输入还原成连续工具轮。其他输入或已回答的内容属于历史。
pub(super) fn voice_context(
    history: &[Message],
    owner: &str,
) -> (Vec<BaseMessage>, Vec<BaseMessage>) {
    let start = history
        .iter()
        .rposition(|row| row.role == "U" || (row.role == "A" && row.calls.is_empty()))
        .filter(|&i| history[i].role == "U" && history[i].id == owner)
        .unwrap_or(history.len());
    let mut prior = voice_messages(history, history);
    let current = prior.split_off(history[..start].iter().filter(|row| !row.progress).count());
    (prior, current)
}

pub(super) fn messages(input: &RoundInput, system: &str) -> Vec<BaseMessage> {
    let history = &input.view.history;
    let mut messages = Vec::with_capacity(history.len() + input.input.len() + 1);
    if !system.trim().is_empty() {
        messages.push(BaseMessage {
            role: "system".into(),
            content: Value::String(system.into()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        });
    }
    messages.extend(history.iter().chain(&input.input).map(project(history)));
    messages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_transcripts_cannot_move_a_late_result_into_the_new_request() {
        let history = [
            Message::user("one", "调高两度"),
            Message::user("two", "调高两度"),
        ];
        let (prior, current) = voice_context(&history, "one");
        assert_eq!(prior.len(), 2);
        assert!(current.is_empty());
        let (prior, current) = voice_context(&history, "two");
        assert_eq!(prior.len(), 1);
        assert_eq!(current.len(), 1);
    }

    #[test]
    fn answered_turn_and_progress_are_not_the_current_tool_batch() {
        let mut progress = Message::user("p", "执行中");
        progress.role = "T".to_owned();
        progress.progress = true;
        let mut answer = Message::user("a", "已打开车窗");
        answer.role = "A".to_owned();
        let history = [Message::user("one", "开窗并调温"), progress, answer];
        let (prior, current) = voice_context(&history, "one");
        assert_eq!(prior.len(), 2);
        assert!(current.is_empty());
        assert!(voice_messages(&history[1..2], &history).is_empty());
    }
}
