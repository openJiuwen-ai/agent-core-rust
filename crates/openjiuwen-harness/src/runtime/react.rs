//! Native ReAct implementation of the generic harness runtime factory.

use crate::{
    factory::ToolCatalog, rails::ModelBudgetRailFactory, runtime::*, schema::HarnessBindOptions,
};
use std::sync::Arc;

#[derive(Clone)]
pub struct ReactHarnessFactory {
    store: Arc<dyn store::SessionStore>,
    pub agent_factory: Arc<dyn ReactAgentFactory>,
    pub gate: Arc<dyn ToolGate>,
    catalog: ToolCatalog,
    pub config: ReactRuntimeConfig,
    rails: Vec<Arc<dyn HarnessRailFactory>>,
    pub state_provider: Option<Arc<dyn ContextStateProvider>>,
}

impl ReactHarnessFactory {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        store: Arc<dyn store::SessionStore>,
        agent_factory: Arc<dyn ReactAgentFactory>,
        gate: Arc<dyn ToolGate>,
        catalog: ToolCatalog,
        config: ReactRuntimeConfig,
        rails: Vec<Arc<dyn HarnessRailFactory>>,
        state_provider: Option<Arc<dyn ContextStateProvider>>,
    ) -> Result<Self> {
        if config.max_iterations == 0 {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "invalid harness config",
            ));
        }
        Ok(Self {
            store,
            agent_factory,
            gate,
            catalog,
            config,
            rails,
            state_provider,
        })
    }

    pub fn bind_runtime(
        &self,
        context: ToolExecutionContext,
        mut options: HarnessBindOptions,
    ) -> Result<Arc<ReactRuntime>> {
        if let Some(budget) = options.model_budget.take() {
            options
                .rails
                .push(Arc::new(ModelBudgetRailFactory::new(budget)));
        }
        let base = self.agent_factory.clone();
        let refresh = base.clone();
        let rails = self
            .rails
            .iter()
            .cloned()
            .chain(options.rails)
            .collect::<Vec<_>>();
        let create: Arc<dyn ReactAgentFactory> = Arc::new(move |ctx: &ToolExecutionContext| {
            let mut agent = base.create(ctx)?;
            for rail in &rails {
                rail.install(ctx, &mut agent)?;
            }
            Ok(agent)
        });
        let factory: Arc<dyn ReactAgentFactory> = Arc::new(RefreshingFactory { create, refresh });
        let (tools, schemas) = self.catalog.allowed_parts(&context.allowed_tools);
        let mut runtime = ReactRuntime::new(
            context,
            self.store.clone(),
            factory,
            self.gate.clone(),
            tools,
            schemas,
            self.config.clone(),
        )?;
        if let Some(provider) = &self.state_provider {
            runtime = runtime.with_state_provider(provider.clone());
        }
        Ok(Arc::new(runtime))
    }

    pub fn set_agent_factory(&mut self, factory: Arc<dyn ReactAgentFactory>) {
        self.agent_factory = factory;
    }

    pub fn set_gate(&mut self, gate: Arc<dyn ToolGate>) {
        self.gate = gate;
    }

    pub fn set_state_provider(&mut self, provider: Arc<dyn ContextStateProvider>) {
        self.state_provider = Some(provider);
    }

    pub fn schemas_mut(&mut self) -> &mut [openjiuwen_core::foundation::tool::tool_info::ToolInfo] {
        self.catalog.schemas_mut()
    }

    pub fn replace_tools(&mut self, tools: Vec<Arc<dyn ContextualTool>>) -> Result<()> {
        self.catalog.replace_tools(tools)
    }
}

impl HarnessRuntimeFactory for ReactHarnessFactory {
    fn bind(
        &self,
        context: ToolExecutionContext,
        options: HarnessBindOptions,
    ) -> Result<Arc<dyn AgentRuntime>> {
        Ok(self.bind_runtime(context, options)?)
    }
}

struct RefreshingFactory {
    create: Arc<dyn ReactAgentFactory>,
    refresh: Arc<dyn ReactAgentFactory>,
}

impl ReactAgentFactory for RefreshingFactory {
    fn create(
        &self,
        context: &ToolExecutionContext,
    ) -> Result<openjiuwen_core::single_agent::react_agent::ReActAgent> {
        self.create.create(context)
    }

    fn refresh_model(
        &self,
        context: &ToolExecutionContext,
        agent: &mut openjiuwen_core::single_agent::react_agent::ReActAgent,
    ) -> Result<()> {
        self.refresh.refresh_model(context, agent)
    }
}
