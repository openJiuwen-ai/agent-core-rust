use super::*;
pub(super) fn scope() -> Scope {
    Scope {
        tenant_id: "tenant".into(),
        agent_id: "agent".into(),
        device_id: "device".into(),
        session_id: "session".into(),
    }
}
pub(super) fn definition(config: &str) -> Definition {
    Definition {
        agent_id: "agent".into(),
        role: "SA".into(),
        config_json: config.into(),
        pre: vec![],
        race: vec![],
    }
}
pub(super) fn input(id: &str) -> Input {
    Input {
        input_id: id.into(),
        text: id.into(),
        reply_to: None,
        remaining: Duration::from_secs(300),
        attributes: Attributes::new(),
    }
}
pub(super) fn named(id: &str, name: &str) -> Call {
    Call {
        call_id: id.into(),
        name: name.into(),
        arguments_json: "{}".into(),
    }
}
pub(super) fn call(id: &str) -> Call {
    named(id, "local")
}
pub(super) fn answer(text: &str, calls: Vec<Call>) -> Answer {
    Answer {
        text: text.into(),
        calls,
        ..Default::default()
    }
}
pub(super) fn frame(seq: u64, text: &str, calls: Vec<Call>) -> Frame {
    Frame {
        seq,
        final_answer: Some(answer(text, calls)),
        ..Default::default()
    }
}
pub(super) fn fact(kind: ReportKind, body: &str) -> Report {
    Report {
        evidence: SendEvidence::Sent,
        answerable: matches!(
            kind,
            ReportKind::Working | ReportKind::Failed | ReportKind::Completed
        ),
        ..Report::new(kind, format!("{kind:?}"), body)
    }
}
pub(super) struct Scenario {
    pub ports: Arc<RecordingPorts>,
    pub agent: Agent,
    pub session: Session,
    pub da: bool,
}
impl std::ops::Deref for Scenario {
    type Target = RecordingPorts;
    fn deref(&self) -> &Self::Target {
        &self.ports
    }
}
impl Scenario {
    pub async fn new(config: &str) -> Self {
        Self::custom(definition(config), |_, _| {}).await
    }
    pub async fn custom(
        def: Definition,
        adapt: impl FnOnce(&Arc<RecordingPorts>, &mut Bindings),
    ) -> Self {
        let ports = Arc::new(RecordingPorts::default());
        ports.policies.lock().unwrap().insert(
            "local".into(),
            Policy {
                progress_allowed: true,
                ..Default::default()
            },
        );
        let mut bindings = ports.bindings();
        adapt(&ports, &mut bindings);
        let da = def.role == "DA";
        let agent = SessionEngine::start(def, bindings).unwrap();
        assert_eq!(
            agent.refresh_capabilities("tenant", "local").await.status,
            "APPLIED"
        );
        let session = agent
            .open_session(scope(), Attributes::new())
            .await
            .unwrap();
        Self {
            ports,
            agent,
            session,
            da,
        }
    }
    pub async fn user(&self, id: &str) -> RequestReceipt {
        let r = self.session.submit(if self.da {
            delegated(id, 120000)
        } else {
            input(id)
        });
        pump().await;
        r
    }
    pub fn sink(&self) -> FrameSink {
        self.sinks.lock().unwrap().last().unwrap().clone()
    }
    pub async fn finish(&self, text: &str, calls: Vec<Call>) {
        self.end(1, text, calls).await;
    }
    pub async fn end(&self, seq: u64, text: &str, calls: Vec<Call>) {
        assert_eq!(
            self.sink().accept(frame(seq, text, calls)).status,
            "ACCEPTED"
        );
        pump().await;
    }
    pub async fn chunk(&self, seq: u64, text: &str, tool: bool) {
        assert_eq!(
            self.sink()
                .accept(Frame {
                    seq,
                    text_delta: text.into(),
                    has_tool_delta: tool,
                    final_answer: None
                })
                .status,
            "ACCEPTED"
        );
        pump().await;
    }
    pub async fn turn(&self, id: &str, calls: Vec<Call>) {
        self.user(id).await;
        assert_eq!(self.last().view.origin_id, id);
        self.finish("", calls).await;
    }
    pub async fn report(&self, n: usize, report: Report) {
        assert_eq!(
            self.bound.lock().unwrap()[n].report(report).status,
            "ACCEPTED"
        );
        pump().await;
    }
    pub async fn tool(&self, n: usize, text: &str) {
        self.report(n, fact(ReportKind::Completed, text)).await;
    }
    pub fn history(&self) -> String {
        self.writes
            .lock()
            .unwrap()
            .iter()
            .flat_map(|w| &w.segment)
            .map(|m| m.role.as_str())
            .collect()
    }
    pub fn last(&self) -> RoundInput {
        self.requests.lock().unwrap().last().unwrap().clone()
    }
    pub fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
    pub fn bodies(&self) -> Vec<String> {
        self.last().input.into_iter().map(|m| m.content).collect()
    }
}
