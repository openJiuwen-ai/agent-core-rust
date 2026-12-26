//! 保证先宣布任务再发进度，终态只记一次并交给调用层写回。
use super::{task_snapshots::TaskSnapshots, *};
use std::collections::VecDeque;

pub(super) fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
pub(super) fn response(id: &Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

#[derive(Default)]
struct State {
    announced: bool,
    terminal: Option<Value>,
    publishing: bool,
    pending: VecDeque<Value>,
}

/// 绑定 RPC 请求标识、任务快照和流接收者。可在会话回调与请求线程间共享。
pub struct A2aRpcPublisher {
    id: Value,
    snapshots: Arc<Mutex<TaskSnapshots>>,
    send: A2aRpcSend,
    events: Box<dyn Fn(Value) + Send + Sync>,
    state: Mutex<State>,
}
impl A2aRpcPublisher {
    pub(super) fn new(
        id: Value,
        snapshots: Arc<Mutex<TaskSnapshots>>,
        send: A2aRpcSend,
        events: Box<dyn Fn(Value) + Send + Sync>,
    ) -> Self {
        Self {
            id,
            snapshots,
            send,
            events,
            state: Mutex::default(),
        }
    }
    fn task(&self, address: &str, status: Value, terminal: bool) -> Value {
        let task = json!({"id":address,"contextId":self.send.context_id,"status":status});
        lock(&self.snapshots).put(address, &self.send.link, &task, terminal);
        response(&self.id, json!({"task":task}))
    }
    fn announce_locked(&self, state: &mut State, address: &str) {
        if state.announced || !self.send.stream {
            return;
        }
        state.announced = true;
        state
            .pending
            .push_back(self.task(address, json!({"state":"TASK_STATE_SUBMITTED"}), false));
    }
    // 在锁外调用宿主。重入时由正在发送的线程继续排空，避免回调持锁造成死锁。
    fn flush(&self) {
        let mut state = lock(&self.state);
        if state.publishing {
            return;
        }
        state.publishing = true;
        while let Some(frame) = state.pending.pop_front() {
            drop(state);
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (self.events)(frame)))
                .is_err()
            {
                log::warn!("A2A stream receiver failed");
            }
            state = lock(&self.state);
        }
        state.publishing = false;
    }
    /// 流式请求首次调用时发出 SUBMITTED。重复宣布不改写已有任务。
    pub fn announce(&self, address: &str) {
        self.announce_locked(&mut lock(&self.state), address);
        self.flush();
    }
    /// 按委派回执类型发布进度、记录最终回答或失败。最终响应由 terminal 读取。
    ///
    /// # Errors
    /// 元数据必须是 JSON 对象。
    pub fn accept(&self, reply: &Reply, text: &str, mut metadata: Value) -> RpcResult<()> {
        let mut state = lock(&self.state);
        if state.terminal.is_some() {
            return Ok(());
        }
        if !metadata.is_object() {
            return Err(RpcFailure::invalid_input("invalid A2A response metadata"));
        }
        self.announce_locked(&mut state, &reply.target);
        let tag = match reply.kind.as_str() {
            "PROGRESS" => "WORKING",
            "CANCELLED" => "CANCELED",
            "FINAL" if reply.reason == "NEEDS_INPUT" => "INPUT_REQUIRED",
            "FINAL" => "COMPLETED",
            _ => "FAILED",
        };
        metadata["reason"] = json!(reply.reason);
        let message = json!({"messageId":reply.receipt_id,"contextId":self.send.context_id,"role":"ROLE_AGENT",
            "parts":[{"text":text}],"metadata":metadata});
        let final_reply = reply.kind != "PROGRESS";
        let packet = self.task(
            &reply.target,
            json!({"state":format!("TASK_STATE_{tag}"),"message":message}),
            final_reply,
        );
        if final_reply {
            state.terminal = Some(packet);
        } else if self.send.stream {
            state.pending.push_back(packet);
        }
        drop(state);
        self.flush();
        Ok(())
    }
    /// 读取首个终态，进度和后续提交不能覆盖它。
    pub fn terminal(&self) -> Option<Value> {
        lock(&self.state).terminal.clone()
    }
    /// 没有收到委派终态时，以同步回答生成完成快照。已收到终态时原样返回。
    pub fn completed(&self, address: &str, answer: &str) -> Value {
        let mut state = lock(&self.state);
        if let Some(terminal) = &state.terminal {
            return terminal.clone();
        }
        self.announce_locked(&mut state, address);
        let message = json!({"messageId":self.send.message_id,"contextId":self.send.context_id,"role":"ROLE_AGENT",
            "parts":[{"text":answer}]});
        let packet = self.task(
            address,
            json!({"state":"TASK_STATE_COMPLETED","message":message}),
            true,
        );
        state.terminal = Some(packet.clone());
        drop(state);
        self.flush();
        packet
    }
    /// 生成与请求 ID 匹配的任务错误。reason 只应包含允许对外展示的文本。
    pub fn failure(&self, reason: &str) -> Value {
        error(&self.id, -32001, reason)
    }
    /// 生成提交失败响应，不透传内部错误。
    pub fn submission_failed(&self) -> Value {
        error(&self.id, -32000, "submission failed")
    }
}
