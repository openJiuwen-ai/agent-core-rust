//! Generic harness assembly.

use crate::runtime::{
    ContextStateProvider, ContextualTool, ErrorKind, HarnessRailFactory, ReactAgentFactory,
    ReactRuntimeConfig, Result, RuntimeError,
};
use openjiuwen_core::foundation::tool::tool_info::ToolInfo;
use std::{collections::BTreeSet, sync::Arc};

pub use crate::runtime::react::ReactHarnessFactory;

/// Contributes a coherent set of model tools to a harness assembly.
pub trait CapabilityProvider: Send + Sync {
    fn contribute(&self, catalog: &mut ToolCatalog) -> Result<()>;
}

/// Validated one-to-one tool implementation/schema catalog.
#[derive(Clone, Default)]
pub struct ToolCatalog {
    tools: Vec<Arc<dyn ContextualTool>>,
    schemas: Vec<ToolInfo>,
    names: BTreeSet<String>,
}

impl ToolCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        tool: Arc<dyn ContextualTool>,
        schema: ToolInfo,
    ) -> Result<&mut Self> {
        let name = tool.name();
        if name.trim().is_empty()
            || schema.name != name
            || !schema.parameters.is_object()
            || !self.names.insert(name.to_owned())
        {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "invalid or duplicate harness tool registration",
            ));
        }
        self.tools.push(tool);
        self.schemas.push(schema);
        Ok(self)
    }

    pub fn extend(&mut self, provider: &dyn CapabilityProvider) -> Result<&mut Self> {
        provider.contribute(self)?;
        Ok(self)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.iter().map(String::as_str)
    }

    pub fn parts(&self) -> (Vec<Arc<dyn ContextualTool>>, Vec<ToolInfo>) {
        (self.tools.clone(), self.schemas.clone())
    }

    pub fn allowed_parts(
        &self,
        allowlist: &BTreeSet<String>,
    ) -> (Vec<Arc<dyn ContextualTool>>, Vec<ToolInfo>) {
        self.tools
            .iter()
            .cloned()
            .zip(self.schemas.iter().cloned())
            .filter(|(_, schema)| allowlist.contains(&schema.name))
            .unzip()
    }

    pub fn schemas_mut(&mut self) -> &mut [ToolInfo] {
        &mut self.schemas
    }

    pub fn replace_tools(&mut self, tools: Vec<Arc<dyn ContextualTool>>) -> Result<()> {
        let names = tools
            .iter()
            .map(|tool| tool.name())
            .collect::<BTreeSet<_>>();
        let schemas = self
            .schemas
            .iter()
            .map(|schema| schema.name.as_str())
            .collect::<BTreeSet<_>>();
        if names != schemas || tools.len() != self.schemas.len() {
            return Err(RuntimeError::new(
                ErrorKind::InvalidInput,
                "replacement tools must preserve the catalog schema set",
            ));
        }
        self.tools = tools;
        Ok(())
    }
}

impl CapabilityProvider for ToolCatalog {
    fn contribute(&self, catalog: &mut ToolCatalog) -> Result<()> {
        for (tool, schema) in self.tools.iter().cloned().zip(self.schemas.iter().cloned()) {
            catalog.register(tool, schema)?;
        }
        Ok(())
    }
}

/// Builds a generic native ReAct harness without product policy.
pub struct HarnessBuilder {
    store: Arc<dyn crate::runtime::store::SessionStore>,
    agent_factory: Arc<dyn ReactAgentFactory>,
    gate: Arc<dyn crate::runtime::ToolGate>,
    config: ReactRuntimeConfig,
    catalog: ToolCatalog,
    rails: Vec<Arc<dyn HarnessRailFactory>>,
    state_provider: Option<Arc<dyn ContextStateProvider>>,
}

impl HarnessBuilder {
    pub fn new(
        store: Arc<dyn crate::runtime::store::SessionStore>,
        agent_factory: Arc<dyn ReactAgentFactory>,
        gate: Arc<dyn crate::runtime::ToolGate>,
        config: ReactRuntimeConfig,
    ) -> Self {
        Self {
            store,
            agent_factory,
            gate,
            config,
            catalog: ToolCatalog::new(),
            rails: Vec::new(),
            state_provider: None,
        }
    }

    pub fn capability(mut self, provider: &dyn CapabilityProvider) -> Result<Self> {
        self.catalog.extend(provider)?;
        Ok(self)
    }

    pub fn tool(mut self, tool: Arc<dyn ContextualTool>, schema: ToolInfo) -> Result<Self> {
        self.catalog.register(tool, schema)?;
        Ok(self)
    }

    pub fn rail(mut self, rail: Arc<dyn HarnessRailFactory>) -> Self {
        self.rails.push(rail);
        self
    }

    pub fn state_provider(mut self, provider: Arc<dyn ContextStateProvider>) -> Self {
        self.state_provider = Some(provider);
        self
    }

    pub fn build(self) -> Result<ReactHarnessFactory> {
        ReactHarnessFactory::new(
            self.store,
            self.agent_factory,
            self.gate,
            self.catalog,
            self.config,
            self.rails,
            self.state_provider,
        )
    }
}
