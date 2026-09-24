//! Standard coding capabilities. Product-only tools are intentionally excluded.

use crate::{
    factory::{CapabilityProvider, ToolCatalog},
    runtime::Result,
    services::{lsp::LspService, memory::MemoryService},
    tools::{
        files::FileService,
        memory::{MemoryLimits, MemoryTool},
        process::ProcessService,
        services::{Service, ServiceTool},
        CodingTool,
    },
};
use std::{collections::BTreeSet, sync::Arc};

#[derive(Clone)]
pub struct CodingProfile {
    files: FileService,
    processes: ProcessService,
    lsp: Option<LspService>,
    services: Vec<Service>,
    memory: Option<(Arc<dyn MemoryService>, MemoryLimits)>,
    excluded: BTreeSet<String>,
}

impl CodingProfile {
    pub fn new(files: FileService, processes: ProcessService) -> Self {
        Self {
            files,
            processes,
            lsp: None,
            services: Vec::new(),
            memory: None,
            excluded: BTreeSet::new(),
        }
    }

    pub fn with_lsp(mut self, lsp: LspService) -> Self {
        self.lsp = Some(lsp);
        self
    }

    pub fn with_service(mut self, service: Service) -> Self {
        self.services.push(service);
        self
    }

    pub fn with_memory(mut self, service: Arc<dyn MemoryService>, limits: MemoryLimits) -> Self {
        self.memory = Some((service, limits));
        self
    }

    pub fn without_tool(mut self, name: impl Into<String>) -> Self {
        self.excluded.insert(name.into());
        self
    }

    fn included(&self, name: &str) -> bool {
        !self.excluded.contains(name)
    }
}

impl CapabilityProvider for CodingProfile {
    fn contribute(&self, catalog: &mut ToolCatalog) -> Result<()> {
        let tools = match &self.lsp {
            Some(lsp) => {
                CodingTool::all_with_lsp(self.files.clone(), self.processes.clone(), lsp.clone())
            }
            None => CodingTool::all(self.files.clone(), self.processes.clone()),
        };
        for tool in tools {
            if self.included(tool.card().name()) {
                catalog.register(tool.clone(), tool.card().tool_info())?;
            }
        }
        for service in &self.services {
            for tool in ServiceTool::all(service.clone()) {
                if self.included(tool.card().name()) {
                    catalog.register(tool.clone(), tool.card().tool_info())?;
                }
            }
        }
        if let Some((memory, limits)) = &self.memory {
            for tool in MemoryTool::all(memory.clone(), limits.clone())? {
                if self.included(tool.card().name()) {
                    catalog.register(tool.clone(), tool.card().tool_info())?;
                }
            }
        }
        Ok(())
    }
}
