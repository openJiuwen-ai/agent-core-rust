//! 每次委派只发送一次业务请求。断流后仅允许读取已确认属于当前调用的任务。
use super::{a2a_artifacts::A2aArtifacts, *};
use std::panic::{catch_unwind, AssertUnwindSafe};

pub(super) struct A2aTaskStream {
    attempt: Arc<ProtocolAttempt>,
    call: RemoteCall,
    address: Url,
    headers: Attributes,
    confirm: Box<dyn Fn(u64) + Send + Sync>,
    observer: Option<Observer>,
    artifacts: A2aArtifacts,
    task_id: String,
    inspectable: bool,
    question: Option<Value>,
}
impl A2aTaskStream {
    pub(super) fn new(
        attempt: Arc<ProtocolAttempt>,
        call: RemoteCall,
        address: Url,
        headers: Attributes,
        confirm: Box<dyn Fn(u64) + Send + Sync>,
        observer: Option<Observer>,
    ) -> Self {
        Self {
            attempt,
            call,
            address,
            headers,
            confirm,
            observer,
            artifacts: A2aArtifacts::default(),
            task_id: String::new(),
            inspectable: false,
            question: None,
        }
    }
    fn request(&self, method: &str, params: Value, remaining: Duration) -> RpcRequest {
        RpcRequest::new(
            self.address.clone(),
            self.headers.clone(),
            method,
            params,
            remaining,
        )
    }
    pub(super) async fn send(mut self, params: Value, stream: bool) -> RpcResult<()> {
        let attempt = self.attempt.clone();
        let method = if stream {
            "SendStreamingMessage"
        } else {
            "SendMessage"
        };
        let send = self.request(method, params, attempt.remaining()?);
        let sent = attempt
            .rpc(send, true, |frame| {
                self.accept(frame, false)?;
                Ok(attempt.terminal())
            })
            .await;
        if let Err(error) = sent {
            if error.peer_responded
                || !self.inspectable
                || attempt.terminal()
                || error.evidence == SendEvidence::NotExecuted
            {
                return Err(error);
            }
        }
        if attempt.terminal() || !self.inspectable || attempt.cancelled() {
            return Ok(());
        }
        if let Ok(remaining) = attempt.remaining() {
            let get = self.request("GetTask", json!({"id":self.task_id}), remaining);
            let mut replies = Vec::new();
            let read = attempt
                .rpc(get, false, |frame| {
                    replies.push(frame);
                    Ok(false)
                })
                .await;
            if read.is_ok() && replies.len() == 1 {
                // 读取仅补足答案。返回了其他任务或无效快照时不得覆盖已知问题。
                let _ = self.accept(replies.remove(0), true);
            }
        }
        if !attempt.terminal() {
            if let Some(question) = self.question.take() {
                self.emit(ReportKind::NeedsInput, question);
            }
        }
        Ok(())
    }
    fn bind(&mut self, id: &str, typed: bool, read: bool) -> RpcResult<()> {
        if id.trim().is_empty() {
            if read {
                return Err(RpcFailure::response("unidentified A2A task"));
            }
            return Ok(());
        }
        if !self.task_id.is_empty() && self.task_id != id {
            return Err(RpcFailure::response("different A2A task"));
        }
        self.inspectable |= typed;
        if !self.task_id.is_empty() {
            return Ok(());
        }
        self.task_id = id.into();
        let cancel = self.request("CancelTask", json!({"id":id}), Duration::from_secs(3));
        let expected = id.to_string();
        self.attempt.bind_task(cancel, move |attempt, ack| {
            let outcome = if text(&ack, "id") != expected {
                "UNKNOWN"
            } else {
                match state(&ack["status"]).as_str() {
                    "CANCELED" | "CANCELLED" => "APPLIED",
                    "REJECTED" | "FAILED" => "REJECTED",
                    _ => "UNKNOWN",
                }
            };
            attempt.control_outcome(&format!("CANCEL_{outcome}"));
            attempt.report(
                ReportKind::Control,
                json!({"cancelStatus":outcome}),
                None,
                false,
            );
        });
        Ok(())
    }

    fn accept(&mut self, frame: Value, read: bool) -> RpcResult<()> {
        let nested = [
            "task",
            "statusUpdate",
            "status_update",
            "artifactUpdate",
            "artifact_update",
        ]
        .iter()
        .find_map(|k| frame.get(k).filter(|v| v.is_object()));
        let task = nested.unwrap_or(&frame);
        let id = ["taskId", "task_id", "id"]
            .iter()
            .map(|k| text(task, k))
            .find(|s| !s.trim().is_empty())
            .unwrap_or_default();
        self.bind(
            id,
            nested.is_some() || task.get("id").is_some() && task.get("status").is_some(),
            read,
        )?;
        if !read {
            if let Some(observer) = self.observer.as_ref() {
                let _ = catch_unwind(AssertUnwindSafe(|| observer(&frame)));
            }
        }
        self.artifacts.apply(task)?;
        let status = task.get("status").filter(|s| s.is_object());
        let message = status
            .unwrap_or(task)
            .get("message")
            .filter(|m| m.is_object());
        let mut state = state(&task["status"]);
        let progress = self.artifacts.select(true);
        if state.is_empty()
            && message.is_none()
            && task.get("artifact").is_some()
            && !progress.is_empty()
        {
            state = "WORKING".into();
        }
        let kind = match state.as_str() {
            "COMPLETED" => ReportKind::Completed,
            "INPUT_REQUIRED" => ReportKind::NeedsInput,
            "FAILED" | "REJECTED" | "AUTH_REQUIRED" => ReportKind::Failed,
            "CANCELED" | "CANCELLED" => ReportKind::Cancelled,
            "WORKING"
                if message.is_some_and(|m| text(&m["metadata"], "reason") != "CONTROL")
                    || !progress.is_empty() =>
            {
                ReportKind::Working
            }
            "WORKING" => ReportKind::Control,
            _ if message.is_some() && status.is_none() => ReportKind::Completed,
            _ => ReportKind::Control,
        };
        if matches!(kind, ReportKind::Control | ReportKind::Cancelled) {
            self.attempt.report(kind, task.clone(), None, false);
            return Ok(());
        }
        let selected = if kind == ReportKind::Working {
            progress
        } else {
            self.artifacts.select(false)
        };
        if matches!(kind, ReportKind::NeedsInput | ReportKind::Completed)
            && selected.is_empty()
            && !message.is_some_and(has_content)
        {
            if kind == ReportKind::NeedsInput {
                if self.inspectable {
                    self.question = Some(task.clone());
                } else {
                    self.emit(kind, task.clone());
                }
            }
            return Ok(());
        }
        let mut result = match message {
            Some(m) => m.clone(),
            None if selected.is_empty() => task.clone(),
            None => json!({}),
        };
        if result.get("metadata").is_none() && task.get("metadata").is_some() {
            result["metadata"] = task["metadata"].clone();
        }
        A2aArtifacts::attach(&mut result, selected);
        self.emit(kind, result);
        Ok(())
    }
    fn emit(&self, kind: ReportKind, mut result: Value) {
        if !result["metadata"].is_object() {
            result["metadata"] = json!({});
        }
        let meta = &mut result["metadata"];
        if matches!(kind, ReportKind::Completed | ReportKind::NeedsInput) {
            if let Some(rev) = meta["revision"]
                .as_u64()
                .or_else(|| meta["revision"].as_str()?.parse().ok())
                .filter(|v| *v > 0)
            {
                (self.confirm)(rev);
            }
        }
        let call = &self.call;
        meta["sourceAgent"] = json!(call.name);
        meta["sourceCallId"] = json!(call.call_id);
        meta["operationKey"] = json!(call.operation_key);
        if !self.task_id.is_empty() {
            meta["remoteTaskId"] = json!(self.task_id);
        }
        let silent = kind == ReportKind::Completed
            && !self.task_id.is_empty()
            && result.get("artifacts").is_none()
            && silent(&result);
        self.attempt.report(kind, result, None, !silent);
    }
}
fn state(status: &Value) -> String {
    text(status, "state")
        .to_ascii_uppercase()
        .replace('-', "_")
        .trim_start_matches("TASK_STATE_")
        .to_owned()
}
fn has_content(message: &Value) -> bool {
    let meta = &message["metadata"];
    message["parts"].as_array().is_some_and(|p| !p.is_empty())
        || silent(message)
        || meta.get("business_status").is_some()
        || meta.get("result_text").is_some()
        || meta["facts"].as_array().is_some_and(|f| !f.is_empty())
}
fn silent(message: &Value) -> bool {
    let meta = &message["metadata"];
    text(meta, "reason") == "SILENT"
        && ["facts", "delivered"]
            .iter()
            .all(|k| meta[*k].as_array().is_some_and(Vec::is_empty))
        && message["parts"].as_array().is_some_and(|parts| {
            parts
                .iter()
                .all(|p| p.as_object().is_some_and(|o| o.len() == 1) && p["text"] == "")
        })
}
