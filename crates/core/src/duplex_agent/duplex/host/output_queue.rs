//! 宿主可按会话暂存已封口的输出，放行时机由调用方决定。
use std::collections::VecDeque;

/// 每个宿主会话一个队列。用输入实例标识撤销自己的输出，保持其他输出的顺序。
#[derive(Debug)]
pub struct OutputQueue<K, T> {
    held: VecDeque<(K, T)>,
}

impl<K, T> Default for OutputQueue<K, T> {
    fn default() -> Self {
        Self {
            held: VecDeque::new(),
        }
    }
}

impl<K: PartialEq, T> OutputQueue<K, T> {
    /// 暂存已经完成的输出，同一输入可提交多段。
    pub fn enqueue(&mut self, owner: K, event: T) {
        self.held.push_back((owner, event));
    }

    /// 只移除指定输入尚未放行的输出。
    pub fn discard(&mut self, owner: &K) {
        self.held.retain(|(task, _)| task != owner);
    }

    /// 按入队顺序取走全部暂存输出。
    pub fn release(&mut self) -> impl Iterator<Item = T> + '_ {
        self.held.drain(..).map(|(_, event)| event)
    }
}
