//! 同一冻结轮共享一次匹配窗口，模型窗口独立。回调只持有本次尝试的输出能力。
use super::{
    super::session_api::*,
    boundary,
    capacity_pool::CapacityPool,
    context_engine::ContextEngine,
    hook_dispatch::BoundPorts,
    loop_event::{LoopEvent, Stage},
    scheduler::Clock,
    session_mailbox::SessionMailbox,
    values::*,
};
use futures::FutureExt;
use std::{
    panic::AssertUnwindSafe,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tokio::sync::{mpsc, OnceCell};

// 同一模型管线使用两个出口。判定的中间帧不交付，不向业务轮投递失败或完成事件。
#[derive(Clone)]
enum Destination {
    Round(SessionMailbox),
    Evaluation(mpsc::Sender<PortResult<Answer>>),
}

impl Destination {
    fn post(&self, event: LoopEvent) -> bool {
        let reply = match self {
            Self::Round(mailbox) => return mailbox.post(event),
            Self::Evaluation(reply) => reply,
        };
        match event {
            LoopEvent::Frame(_, frame) => match frame.final_answer {
                Some(answer) => reply.try_send(Ok(answer)).is_ok(),
                None => !reply.is_closed(),
            },
            LoopEvent::Failed(_, _, error) => reply.try_send(Err(error)).is_ok(),
            _ => false,
        }
    }
}

type MatcherWindow = Arc<OnceCell<PortResult<RoundInput>>>;
pub(super) struct RoundGenerator {
    ports: Arc<BoundPorts>,
    clock: Clock,
    context: Arc<ContextEngine>,
    mailbox: SessionMailbox,
    matcher: Mutex<(u64, MatcherWindow)>,
    models: CapacityPool,
}
impl RoundGenerator {
    pub(super) fn new(
        ports: Arc<BoundPorts>,
        clock: Clock,
        context: Arc<ContextEngine>,
        mailbox: SessionMailbox,
        models: CapacityPool,
    ) -> Self {
        Self {
            ports,
            clock,
            context,
            mailbox,
            matcher: Mutex::default(),
            models,
        }
    }
    pub(super) async fn match_input(&self, frozen: Arc<Frozen>, name: String) {
        let epoch = frozen.view.epoch;
        let window = {
            let mut w = self.matcher.lock().unwrap_or_else(|e| e.into_inner());
            if w.0 > epoch {
                return;
            }
            if w.0 != epoch {
                *w = (epoch, Arc::new(OnceCell::new()));
            }
            w.1.clone()
        };
        let result = AssertUnwindSafe(async {
            let input = window
                .get_or_init(|| {
                    self.context.window(
                        boundary::input(&frozen, self.clock.now()),
                        WindowUse::Matcher,
                    )
                })
                .await
                .clone()?;
            self.ports.raw.matchers[&name].match_input(input).await
        })
        .catch_unwind()
        .await
        .unwrap_or_else(|_| Err(PortError::invalid("matcher failed")));
        self.mailbox.post(LoopEvent::Candidate(epoch, name, result));
    }

    async fn prepare(
        &self,
        frozen: &Frozen,
        permit: Permit,
        authority: &Arc<Authority>,
    ) -> PortResult<RoundInput> {
        let mut window = self
            .context
            .window(boundary::input(frozen, self.clock.now()), WindowUse::Model)
            .await?;
        let pool = self.models.clone();
        let clock = self.clock;
        let alive = authority.live(clock);
        let live = Live(Arc::new(move || {
            alive.active() && pool.valid(permit, clock.now())
        }));
        if !live.active() {
            return Err(PortError::invalid("stale generation"));
        }
        window.remaining = boundary::remaining(frozen.deadline, self.clock.now());
        let mut actual = self
            .ports
            .hooks
            .before_model_call(window.clone(), live)
            .await?;
        if actual.input != window.input
            || !boundary::same_view(&window.view, &actual.view)
            || actual.view.revision != window.view.revision
            || actual.tools_allowed != window.tools_allowed
            || actual.remaining > window.remaining
            || !window
                .view
                .environment
                .iter()
                .all(|(k, v)| actual.view.environment.get(k) == Some(v))
        {
            return Err(PortError::invalid("changed frozen input"));
        }
        actual.remaining = actual
            .remaining
            .min(boundary::remaining(frozen.deadline, self.clock.now()));
        Ok(actual)
    }
    pub(super) async fn generate(
        &self,
        frozen: Arc<Frozen>,
        permit: Permit,
        authority: Arc<Authority>,
    ) {
        self.launch(
            frozen,
            permit,
            authority,
            Destination::Round(self.mailbox.clone()),
        )
        .await;
    }

    pub(super) async fn evaluate(&self, frozen: Arc<Frozen>, permit: Permit) -> PortResult<Answer> {
        self.models.fence(permit, frozen.deadline);
        let authority = Authority::new(frozen.deadline);
        let _revoke = authority.revoked.clone().drop_guard();
        let (tx, mut rx) = mpsc::channel(1);
        self.launch(frozen, permit, authority, Destination::Evaluation(tx))
            .await;
        rx.recv()
            .await
            .ok_or_else(|| PortError::invalid("evaluation ended without an answer"))?
    }

    async fn launch(
        &self,
        frozen: Arc<Frozen>,
        permit: Permit,
        authority: Arc<Authority>,
        destination: Destination,
    ) {
        if !self.models.valid(permit, self.clock.now()) {
            return;
        }
        let epoch = frozen.view.epoch;
        let prepared = AssertUnwindSafe(self.prepare(&frozen, permit, &authority))
            .catch_unwind()
            .await
            .unwrap_or_else(|_| Err(PortError::invalid("before model failed")));
        let actual = match prepared {
            Ok(input) => input,
            Err(error) => {
                self.models.stopped(permit);
                destination.post(LoopEvent::Failed(epoch, Stage::Model, error));
                return;
            }
        };
        if !authority.valid(self.clock.now()) || !self.models.take(permit, self.clock.now()) {
            return;
        }
        authority.started.store(true, Ordering::Release);
        let sink = self.sink(actual.clone(), permit, authority, destination.clone());
        match std::panic::catch_unwind(AssertUnwindSafe(|| {
            self.ports.raw.model.generate(actual, sink)
        })) {
            Ok(handle) => self.models.bind(permit, handle),
            Err(_) => {
                self.models.unconfirmed(permit);
                destination.post(LoopEvent::Failed(
                    epoch,
                    Stage::Model,
                    PortError::Failure {
                        reason: "model launch".into(),
                        retryable: true,
                    },
                ));
            }
        }
    }
    fn sink(
        &self,
        actual: RoundInput,
        permit: Permit,
        authority: Arc<Authority>,
        destination: Destination,
    ) -> FrameSink {
        let epoch = actual.view.epoch;
        let id = actual.view.origin_id.clone();
        let clock = self.clock;
        let pool = self.models.clone();
        let ended = Arc::new(AtomicBool::new(false));
        let accept = {
            let ended = ended.clone();
            let pool = pool.clone();
            let mailbox = destination.clone();
            let hooks = self.ports.hooks.clone();
            let id = id.clone();
            let runtime = tokio::runtime::Handle::current();
            Arc::new(move |mut frame: Frame| {
                if !pool.valid(permit, clock.now()) || ended.load(Ordering::Acquire) {
                    return ack(&id, false);
                }
                let Some(answer) = frame.final_answer.take() else {
                    return ack(&id, mailbox.post(LoopEvent::Frame(epoch, frame)));
                };
                if ended.swap(true, Ordering::AcqRel) {
                    return ack(&id, false);
                }
                authority.completed.store(true, Ordering::Release);
                let prefix = authority
                    .prefix
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                let input = actual.clone();
                let live = authority.live(clock);
                let hooks = hooks.clone();
                let mailbox = mailbox.clone();
                runtime.spawn(async move {
                    let answer =
                        AssertUnwindSafe(hooks.after_model_call(input, answer, prefix, live))
                            .catch_unwind()
                            .await
                            .unwrap_or_else(|_| Err(PortError::invalid("after model failed")));
                    let event = match answer {
                        Ok(a) => {
                            frame.final_answer = Some(a);
                            LoopEvent::Frame(epoch, frame)
                        }
                        Err(e) => LoopEvent::Failed(epoch, Stage::Model, e),
                    };
                    mailbox.post(event);
                });
                ack(&id, true)
            })
        };
        let mailbox = destination;
        let fail = Arc::new(move |reason: String, retryable: bool| {
            if !pool.valid(permit, clock.now()) || ended.swap(true, Ordering::AcqRel) {
                return ack(&id, false);
            }
            ack(
                &id,
                mailbox.post(LoopEvent::Failed(
                    epoch,
                    Stage::Model,
                    PortError::Failure { reason, retryable },
                )),
            )
        });
        FrameSink { accept, fail }
    }
}

pub(super) fn ack(id: &str, accepted: bool) -> Receipt {
    if accepted {
        Receipt::new(id, "ACCEPTED", "", 0)
    } else {
        Receipt::new(id, "CLOSED", "closed", 0)
    }
}
