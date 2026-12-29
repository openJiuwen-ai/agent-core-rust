//! 检查点的消息仍使用通用角色。双工行身份和最后一次提交的信息只保存在元数据中。
use super::*;
use serde::{Deserialize, Serialize};

const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Header {
    format: u32,
    revision: u64,
    commit_id: String,
    references: Attributes,
    environment: Attributes,
}

#[derive(Serialize, Deserialize)]
struct Row {
    id: String,
    delivery_id: Option<String>,
    version: i64,
    incomplete: bool,
    prepared_text: Option<String>,
    progress: bool,
    metadata_json: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    checkpoint: Option<Header>,
}

fn invalid() -> PortError {
    PortError::invalid("invalid duplex checkpoint")
}

pub(super) fn encode(snapshot: &Snapshot, commit_id: &str) -> PortResult<Vec<BaseMessage>> {
    if snapshot.history.is_empty() || snapshot.revision == 0 || commit_id.is_empty() {
        return Err(invalid());
    }
    let mut header = Some(Header {
        format: FORMAT,
        revision: snapshot.revision,
        commit_id: commit_id.into(),
        references: snapshot.references.clone(),
        environment: snapshot.environment.clone(),
    });
    let mut rows = Vec::with_capacity(snapshot.history.len());
    for row in snapshot.history.iter() {
        let extra = Row {
            id: row.id.clone(),
            delivery_id: row.delivery_id.clone(),
            version: row.version,
            incomplete: row.incomplete,
            prepared_text: row.prepared_text.clone(),
            progress: row.progress,
            metadata_json: row.metadata_json.clone(),
            checkpoint: header.take(),
        };
        let mut message = context::raw_message(row);
        message.metadata = Some(serde_json::to_value(extra).map_err(|_| invalid())?);
        rows.push(message);
    }
    Ok(rows)
}

fn decode_row(message: BaseMessage) -> PortResult<(Message, Option<Header>)> {
    let extra: Row =
        serde_json::from_value(message.metadata.ok_or_else(invalid)?).map_err(|_| invalid())?;
    let role = match message.role.as_str() {
        "user" => "U",
        "assistant" => "A",
        "tool" => "T",
        _ => return Err(invalid()),
    };
    let Value::String(content) = message.content else {
        return Err(invalid());
    };
    let mut calls = Vec::new();
    for call in message.tool_calls.unwrap_or_default() {
        calls.push(Call {
            call_id: call.id.ok_or_else(invalid)?,
            name: call.name,
            arguments_json: call.arguments,
        });
    }
    if extra.id.trim().is_empty()
        || (role == "T" && (message.tool_call_id.is_none() || extra.delivery_id.is_none()))
        || (role != "A" && (!calls.is_empty() || extra.incomplete))
        || (role != "T" && extra.progress)
        || calls.iter().any(|call| call.call_id.trim().is_empty())
    {
        return Err(invalid());
    }
    let row = Message {
        id: extra.id,
        role: role.into(),
        content,
        calls,
        call_id: message.tool_call_id,
        delivery_id: extra.delivery_id,
        version: extra.version,
        incomplete: extra.incomplete,
        prepared_text: extra.prepared_text,
        progress: extra.progress,
        metadata_json: extra.metadata_json,
    };
    Ok((row, extra.checkpoint))
}

pub(super) fn decode(messages: Vec<BaseMessage>) -> PortResult<(Snapshot, String)> {
    let mut header = None;
    let mut history = Vec::with_capacity(messages.len());
    for message in messages {
        let (row, fields) = decode_row(message)?;
        if history.is_empty() != fields.is_some() {
            return Err(invalid());
        }
        header = header.or(fields);
        history.push(row);
    }
    let header = header.ok_or_else(invalid)?;
    if header.format != FORMAT || header.revision == 0 || header.commit_id.is_empty() {
        return Err(invalid());
    }
    close_unfinished_calls(&mut history);
    let snapshot = Snapshot {
        revision: header.revision,
        history: history.into(),
        references: header.references,
        environment: header.environment,
        degraded: false,
    };
    Ok((snapshot, header.commit_id))
}

// 工具计划可能已经落盘，但对应进程没有收到最终回执。保留已完成的调用和答复，
// 避免把没有配对回执的计划重新送给模型或作为可执行任务恢复。
fn close_unfinished_calls(history: &mut Vec<Message>) {
    let mut results = HashSet::new();
    for row in history.iter_mut().rev() {
        if row.role == "T" && !row.progress {
            if let Some(id) = &row.call_id {
                results.insert(id.clone());
            }
        }
        let planned = row.calls.len();
        row.calls.retain(|c| results.remove(&c.call_id));
        if row.calls.len() != planned {
            row.incomplete = true;
        }
    }
    let mut calls = HashSet::new();
    history.retain(|row| {
        calls.extend(row.calls.iter().map(|c| c.call_id.clone()));
        row.role != "T" || row.call_id.as_ref().is_some_and(|id| calls.contains(id))
    });
}
