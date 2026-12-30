//! 本地模型、工具、历史和输出端口的装配及输入索引。工具组按提交身份回到原始输入。
use super::*;

#[derive(Default)]
struct Active {
    inputs: HashMap<String, Arc<InputPorts>>,
    groups: HashMap<String, Weak<InputPorts>>,
}

pub(super) struct Ports {
    pub(super) agent_id: String,
    pub(super) config: ReactRuntimeConfig,
    pub(super) client: Arc<Client>,
    pub(super) tools: Mutex<BTreeMap<String, ToolCard>>,
    pub(super) policy_names: Mutex<HashSet<String>>,
    pub(super) catalog: tokio::sync::Mutex<Option<HashSet<String>>>,
    active: Mutex<Active>,
    pub(super) stopped: AtomicBool,
    pub(super) checkpoints: checkpoint::Checkpoints,
    // 首次装配或开会话后取走定义，后续输入无法改动本实例的合并参数。
    pub(super) initial: Mutex<Option<Definition>>,
}

impl Ports {
    pub(super) fn create(
        agent_id: String,
        config: ReactRuntimeConfig,
        client: Client,
    ) -> (Arc<Self>, Bindings) {
        let ports = Arc::new(Self {
            agent_id,
            config,
            client: Arc::new(client),
            tools: Default::default(),
            policy_names: Default::default(),
            catalog: Default::default(),
            active: Default::default(),
            stopped: AtomicBool::new(false),
            checkpoints: Default::default(),
            initial: Mutex::default(),
        });
        let inputs = ports.clone();
        let output = SessionOutput::new(move |view| {
            inputs.lookup(view).ok().map(|owner| owner.endpoint.clone())
        });
        let mut bindings = Bindings::new(ports.clone(), Arc::new(output));
        bindings.executors.insert("local".into(), ports.clone());
        bindings.matchers.insert("voice".into(), ports.clone());
        bindings.matchers.insert(
            context::REJECTOR.into(),
            Arc::new(context::RejectionMatcher(ports.clone())),
        );
        bindings.hooks = ports.clone();
        let history = ports.clone();
        bindings.context_factory =
            Arc::new(move |scope, _| Arc::new(context::History::new(scope, history.clone())));
        (ports, bindings)
    }

    pub(super) fn attach(&self, input: Arc<InputPorts>) {
        lock(&self.active).inputs.insert(input.id.clone(), input);
    }

    pub(super) fn bind_group(&self, group: String, input: &Arc<InputPorts>) {
        lock(&self.active)
            .groups
            .insert(group, Arc::downgrade(input));
    }

    pub(super) fn group_owner(&self, group: &str) -> Option<Arc<InputPorts>> {
        lock(&self.active).groups.get(group).and_then(Weak::upgrade)
    }

    pub(super) fn include_active_tools(&self, names: &mut HashSet<String>) {
        for input in lock(&self.active).inputs.values() {
            names.extend(input.cards.keys().cloned());
        }
    }

    pub(super) fn cancel_session(&self, id: &str) {
        let inputs = lock(&self.active)
            .inputs
            .values()
            .filter(|t| t.session_id == id)
            .cloned()
            .collect::<Vec<_>>();
        // 先释放索引锁。取消路径可能同步触发端口收尾。
        for input in inputs {
            input.cancel("session released");
        }
    }

    pub(super) fn lookup(&self, view: &View) -> PortResult<Arc<InputPorts>> {
        let key = view.environment.get("inputId").unwrap_or(&view.origin_id);
        lock(&self.active)
            .inputs
            .get(key)
            .cloned()
            .ok_or_else(|| PortError::invalid("input detached"))
    }
    pub(super) fn remove(&self, id: &str) {
        let mut active = lock(&self.active);
        active.inputs.remove(id);
        active
            .groups
            .retain(|_, turn| turn.upgrade().is_some_and(|t| t.id() != id));
    }
}
