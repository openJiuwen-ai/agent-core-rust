use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::sync::oneshot;

#[derive(Clone, Copy)]
pub(super) enum Start {
    Model(usize),
    Tool(usize),
}

#[derive(Default)]
pub(super) struct RecordingPorts {
    pub loads: AtomicUsize,
    pub requests: Mutex<Vec<RoundInput>>,
    pub sinks: Mutex<Vec<FrameSink>>,
    pub calls: Mutex<Vec<Execution>>,
    pub bound: Mutex<Vec<BoundCall>>,
    pub writes: Mutex<Vec<Write>>,
    pub replies: Mutex<Vec<Reply>>,
    pub said: Mutex<Vec<String>>,
    pub seals: Mutex<Vec<(String, u64, String)>>,
    pub ends: Mutex<Vec<String>>,
    pub completions: Mutex<Vec<Completion>>,
    pub cancels: Arc<Mutex<Vec<String>>>,
    pub policies: Mutex<HashMap<String, Policy>>,
    pub starts: Mutex<Vec<Start>>,
    pub stops: Mutex<Vec<Option<oneshot::Sender<Receipt>>>>,
    pub windows: Mutex<Vec<WindowUse>>,
    pub faults: Mutex<Vec<String>>,
    pub accepted: Mutex<Vec<String>>,
    pub invocations: Mutex<Vec<String>>,
    pub slow_output: std::sync::atomic::AtomicBool,
    pub refuse_replies: AtomicUsize,
    pub annotations: std::sync::atomic::AtomicBool,
}
impl RecordingPorts {
    pub fn bindings(self: &Arc<Self>) -> Bindings {
        let ports = self.clone();
        let mut bindings = Bindings::new(ports.clone(), ports.clone());
        bindings.context_factory = Arc::new(move |_, _| ports.clone());
        bindings.executors.insert("local".into(), self.clone());
        bindings.replies = Some(self.clone());
        bindings.hooks = self.clone();
        bindings
    }
    fn handle(&self, start: Start) -> Handle {
        self.starts.lock().unwrap().push(start);
        let (tx, rx) = oneshot::channel();
        self.stops.lock().unwrap().push(Some(tx));
        let cancels = self.cancels.clone();
        Handle::new(
            move |reason| cancels.lock().unwrap().push(reason),
            async move {
                rx.await
                    .unwrap_or_else(|_| Receipt::new("stop", "UNKNOWN", "", 0))
            },
        )
    }
    pub fn stop(&self, index: usize, status: &str) {
        let tx = self.stops.lock().unwrap()[index].take().unwrap();
        let _ = tx.send(Receipt::new("stop", status, "", 0));
    }
}
#[async_trait]
impl Context for RecordingPorts {
    async fn load(&self, _minimum: u64) -> PortResult<Snapshot> {
        self.loads.fetch_add(1, Ordering::SeqCst);
        Ok(Snapshot::default())
    }
    async fn get_context_window(
        &self,
        input: &RoundInput,
        purpose: WindowUse,
    ) -> PortResult<Vec<Message>> {
        self.windows.lock().unwrap().push(purpose);
        Ok(input
            .view
            .history
            .iter()
            .chain(&input.input)
            .cloned()
            .collect())
    }
    async fn persist(&self, write: &Write) -> PortResult<Receipts> {
        self.writes.lock().unwrap().push(write.clone());
        Ok(write
            .parts
            .keys()
            .map(|k| (k.clone(), Receipt::applied(k, write.revision)))
            .collect())
    }
}
#[async_trait]
impl Hooks for RecordingPorts {
    async fn before_invoke(&self, _: &Scope, _: u64, input: Input) -> PortResult<Input> {
        self.invocations
            .lock()
            .unwrap()
            .push(format!("before:{}", input.input_id));
        Ok(input)
    }
    async fn after_invoke(&self, _: &Scope, _: u64, input: Input, _: Receipt) {
        self.invocations
            .lock()
            .unwrap()
            .push(format!("after:{}", input.input_id));
    }
    async fn before_round(&self, mut view: View, _: Duration, _: Live) -> PortResult<View> {
        if self.annotations.load(Ordering::SeqCst) {
            view.environment
                .insert("annotateInterrupt".into(), "true".into());
        }
        Ok(view)
    }
    async fn after_round(
        &self,
        _: RoundInput,
        answer: Answer,
        completion: Completion,
        _: Live,
    ) -> PortResult<Answer> {
        self.completions.lock().unwrap().push(completion);
        Ok(answer)
    }
    async fn on_model_exception(&self, _: RoundInput, _: u32, reason: String) {
        self.faults.lock().unwrap().push(reason);
    }
    async fn failure(&self, _: View, _: Vec<Message>, _: String) -> PortResult<Answer> {
        Ok(answer("failed", vec![]))
    }
}
impl Model for RecordingPorts {
    fn generate(&self, input: RoundInput, sink: FrameSink) -> Handle {
        self.requests.lock().unwrap().push(input);
        self.sinks.lock().unwrap().push(sink);
        self.handle(Start::Model(self.requests.lock().unwrap().len() - 1))
    }
}
#[async_trait]
impl Tools for RecordingPorts {
    async fn refresh(&self, _: &str, _: &str) -> PortResult<HashMap<String, Policy>> {
        Ok(self.policies.lock().unwrap().clone())
    }
    fn execute(&self, exec: Execution, bound: BoundCall) -> Handle {
        self.calls.lock().unwrap().push(exec);
        self.bound.lock().unwrap().push(bound);
        self.handle(Start::Tool(self.calls.lock().unwrap().len() - 1))
    }
    async fn accepted(&self, _: &str, id: &str, _: u32, _: i64) {
        self.accepted.lock().unwrap().push(id.into());
    }
    async fn on_tool_exception(&self, _: &Execution, _: SendEvidence, reason: &str) {
        self.faults.lock().unwrap().push(reason.into());
    }
}
#[async_trait]
impl Output for RecordingPorts {
    async fn send(&self, view: &View, _: u64, text: String) -> PortResult<Receipt> {
        self.said.lock().unwrap().push(text);
        if self.slow_output.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        Ok(Receipt::applied(&view.origin_id, view.revision))
    }
    async fn seal(&self, view: &View, cursor: u64, completion: &str) -> PortResult<Receipt> {
        self.seals
            .lock()
            .unwrap()
            .push((view.origin_id.clone(), cursor, completion.into()));
        Ok(Receipt::applied(&view.origin_id, view.revision))
    }
    async fn end(&self, view: &View, reason: &str) -> PortResult<Receipt> {
        self.ends.lock().unwrap().push(reason.into());
        Ok(Receipt::applied(&view.origin_id, view.revision))
    }
}
#[async_trait]
impl Replies for RecordingPorts {
    async fn reply(&self, reply: Reply) -> PortResult<Receipt> {
        self.replies.lock().unwrap().push(reply.clone());
        if self
            .refuse_replies
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            return Err(PortError::invalid("offline"));
        }
        Ok(Receipt::applied(reply.receipt_id, 0))
    }
}
