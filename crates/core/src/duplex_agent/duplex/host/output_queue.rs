//! 每个会话各自持有一个输出队列。宿主负责判断何时放行，队列只接收已封口的正文。
use serde_json::Value;
use std::collections::VecDeque;
use tokio::task::Id;

#[derive(Default)]
pub(super) struct OutputQueue {
    held: VecDeque<(Id, Value)>,
}

impl OutputQueue {
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.held.len()
    }

    pub(super) fn enqueue(&mut self, owner: Id, event: Value) {
        self.held.push_back((owner, event));
    }

    // 业务 ID 可以复用。撤销时只匹配当前任务的对象身份。
    pub(super) fn discard(&mut self, owner: Id) {
        self.held.retain(|(task, _)| *task != owner);
    }

    pub(super) fn release(&mut self, ready: &mut VecDeque<Value>) {
        ready.extend(self.held.drain(..).map(|(_, event)| event));
    }
}
