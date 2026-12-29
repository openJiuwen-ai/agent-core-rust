//! 按原始输入定位端点，统一文本分段、重放抑制和封口。合并与补播时机由会话引擎决定。
use super::super::session::*;
use super::lock;
use async_trait::async_trait;
use std::sync::{Arc, Mutex};

/// 持续会话的输出接收端。不同输入可以并发，同一输出目标按确认顺序交付。
#[async_trait]
pub trait SessionObserver: Send + Sync {
    /// 接收增量。返回的 future 完成后再推进该目标的发送游标。
    ///
    /// # Errors
    /// 观察者已关闭或无法接收文本时返回端口错误。
    async fn on_segment(&self, _view: &View, _seq: u64, _text: &str) -> PortResult<()> {
        Ok(())
    }

    /// 只交付本段正文。用户轮、每批工具和静默段都能独立封口。
    ///
    /// # Errors
    /// 宿主不能接收封口时返回端口错误。
    fn on_sealed(&self, view: &View, cursor: u64, completion: &str, text: &str) -> PortResult<()>;

    /// 本次输出因故障或取消结束，不能据此推断整个会话结束。
    fn on_end(&self, _view: &View, _reason: &str) {}

    /// 观察端点交付错误。通知不替代返回给引擎的原始错误。
    fn on_failure(&self, _view: &View, _failure: &PortError) {}
}

#[derive(Default)]
struct Segment {
    part: u64,
    seq: u64,
    sealed: bool,
    text: String,
}
impl Segment {
    fn select(&mut self, part: u64) -> bool {
        if part < self.part || (part == self.part && self.sealed) {
            return false;
        }
        if part != self.part {
            *self = Self {
                part,
                ..Self::default()
            };
        }
        true
    }
}

/// 每次输入绑定一个端点。调用方应保留到关联工具、输出和写入收尾。
pub struct Endpoint {
    observer: Arc<dyn SessionObserver>,
    segment: Mutex<Segment>,
}

impl Endpoint {
    /// 创建不含任何历史段的接收端点。
    pub fn new(observer: Arc<dyn SessionObserver>) -> Self {
        Self {
            observer,
            segment: Mutex::default(),
        }
    }

    async fn send(&self, view: &View, seq: u64, text: &str) -> PortResult<()> {
        {
            let mut segment = lock(&self.segment);
            if !segment.select(view.segment_seq) || seq <= segment.seq {
                return Ok(());
            }
            if seq != segment.seq + 1 {
                return Err(PortError::invalid("missing output part"));
            }
            segment.seq = seq;
            segment.text.push_str(text);
        }
        self.observer.on_segment(view, seq, text).await
    }

    fn seal(&self, view: &View, cursor: u64, completion: &str) -> PortResult<()> {
        let text = {
            let mut segment = lock(&self.segment);
            if !segment.select(view.segment_seq) {
                return Ok(());
            }
            if segment.seq != cursor {
                return Err(PortError::invalid("incomplete output segment"));
            }
            segment.sealed = true;
            std::mem::take(&mut segment.text)
        };
        self.observer.on_sealed(view, cursor, completion, &text)
    }
}

type Lookup = dyn Fn(&View) -> Option<Arc<Endpoint>> + Send + Sync;

/// 可直接装配到 Bindings 的共享输出端口。查找失败时返回 CLOSED，不借用最新输入。
pub struct SessionOutput {
    lookup: Arc<Lookup>,
}

impl SessionOutput {
    /// 按作用域与 `view.environment["inputId"]` 查询引擎绑定的输入端点。
    /// 工具轮的 `origin_id` 是批次标识，不能用它替代输入标识。查询应快速返回，不能等待播放。
    pub fn new(lookup: impl Fn(&View) -> Option<Arc<Endpoint>> + Send + Sync + 'static) -> Self {
        Self {
            lookup: Arc::new(lookup),
        }
    }

    fn closed(view: &View) -> Receipt {
        Receipt::new(&view.origin_id, "CLOSED", "detached", view.revision)
    }
}

#[async_trait]
impl Output for SessionOutput {
    async fn send(&self, view: &View, seq: u64, delta: String) -> PortResult<Receipt> {
        let Some(endpoint) = (self.lookup)(view) else {
            return Ok(Self::closed(view));
        };
        endpoint
            .send(view, seq, &delta)
            .await
            .inspect_err(|e| endpoint.observer.on_failure(view, e))?;
        Ok(Receipt::applied(&view.origin_id, view.revision))
    }

    async fn seal(&self, view: &View, cursor: u64, completion: &str) -> PortResult<Receipt> {
        let Some(endpoint) = (self.lookup)(view) else {
            return Ok(Self::closed(view));
        };
        endpoint
            .seal(view, cursor, completion)
            .inspect_err(|e| endpoint.observer.on_failure(view, e))?;
        Ok(Receipt::new(
            &view.origin_id,
            "APPLIED",
            completion,
            view.revision,
        ))
    }

    async fn end(&self, view: &View, reason: &str) -> PortResult<Receipt> {
        let Some(endpoint) = (self.lookup)(view) else {
            return Ok(Self::closed(view));
        };
        endpoint.observer.on_end(view, reason);
        Ok(Receipt::new(
            &view.origin_id,
            "APPLIED",
            reason,
            view.revision,
        ))
    }
}
