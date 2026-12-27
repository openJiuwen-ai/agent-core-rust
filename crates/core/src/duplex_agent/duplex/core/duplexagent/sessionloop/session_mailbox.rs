//! 一代一个 Tokio 消费任务。观察到的时刻与入队顺序在同一临界区中确定。
use super::{
    async_react_loop::AsyncReactLoop,
    effect::Effect,
    loop_event::{Envelope, LoopEvent},
    scheduler::Clock,
};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

#[derive(Clone)]
pub(super) struct SessionMailbox {
    queue: Arc<Mutex<Sender>>,
    clock: Clock,
}
struct Sender {
    tx: mpsc::UnboundedSender<Envelope>,
    seq: u64,
}

pub(super) type Observer = Arc<dyn Fn(u64, &str, serde_json::Value) + Send + Sync>;

impl SessionMailbox {
    pub(super) fn new(clock: Clock) -> (Self, mpsc::UnboundedReceiver<Envelope>) {
        let (tx, rx) = mpsc::unbounded_channel();
        (
            Self {
                queue: Arc::new(Mutex::new(Sender { tx, seq: 0 })),
                clock,
            },
            rx,
        )
    }
    pub(super) fn post(&self, event: LoopEvent) -> bool {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.seq += 1;
        queue
            .tx
            .send(Envelope {
                seq: queue.seq,
                at: self.clock.now(),
                event,
            })
            .is_ok()
    }

    pub(super) async fn run(
        &self,
        mut rx: mpsc::UnboundedReceiver<Envelope>,
        mut engine: AsyncReactLoop,
        observer: Option<Observer>,
        mut submit: impl FnMut(Effect),
    ) {
        let generation = engine.state.identity.generation;
        let observe = |status: &str, value| {
            if let Some(sink) = &observer {
                // 诊断端口不能影响业务回执和会话生命周期。
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    sink(generation, status, value)
                }));
            }
        };
        let budget = engine.state.config.step_budget;
        let (mut runnable, mut deadline, mut last) = (false, None, 0);
        let mut pending = None;
        let mut steps = 0;
        let mut running = false;
        loop {
            if pending.is_none() {
                pending = rx.try_recv().ok();
            }
            let at = pending.as_ref().map_or_else(|| self.clock.now(), |e| e.at);
            let seq = pending.as_ref().map_or(last, |e| e.seq);
            let event = if deadline.is_some_and(|due| due <= at) {
                Envelope {
                    seq,
                    at,
                    event: LoopEvent::Tick,
                }
            } else if let Some(head) = pending.take() {
                head
            } else if runnable {
                Envelope {
                    seq,
                    at,
                    event: LoopEvent::Advance,
                }
            } else {
                if running {
                    observe("IDLE", serde_json::Value::Null);
                    running = false;
                }
                tokio::select! {
                    head = rx.recv() => match head {
                        Some(item) => pending = Some(item),
                        None => break,
                    },
                    _ = self.clock.until(deadline) => {}
                }
                continue;
            };
            if !running {
                observe("RUNNING", serde_json::Value::Null);
                running = true;
            }
            last = event.seq;
            let result = engine.step(event);
            runnable = result.runnable;
            deadline = result.deadline;
            if result.closed {
                rx.close();
            }
            for intent in result.effects {
                match intent {
                    Effect::Trace(event) => observe("TRACE", event),
                    other => submit(other),
                }
            }
            if result.closed {
                break;
            }
            steps += 1;
            if steps >= budget {
                observe("SCHEDULED", serde_json::Value::Null);
                running = false;
                steps = 0;
                tokio::task::yield_now().await;
            }
        }
        observe("CLOSED", serde_json::Value::Null);
    }
}
