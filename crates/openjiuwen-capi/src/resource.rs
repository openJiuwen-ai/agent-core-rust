use std::sync::Arc;

use openjiuwen_core::runner::base::TagMatchStrategy;
use openjiuwen_core::runner::runner::Runner;

use crate::abi::{OpenJiuwenToolCallbacks, OpenJiuwenToolCard};
use crate::agent::build_tool_card;
use crate::callback_tool::CallbackTool;
use crate::runtime::RuntimeInner;

pub unsafe fn register_tool(
    runtime: &RuntimeInner,
    card: &OpenJiuwenToolCard,
    callbacks: OpenJiuwenToolCallbacks,
) -> Result<(), String> {
    let card = build_tool_card(card)?;
    let tool = Arc::new(CallbackTool::new(card, callbacks)?);
    let manager = Runner::resource_mgr();
    runtime.runtime.block_on(async move {
        manager.write().await.add_tool(tool, false);
    });
    Ok(())
}

pub fn unregister_tool(runtime: &RuntimeInner, name: &str) -> Result<(), String> {
    let manager = Runner::resource_mgr();
    let removed = runtime.runtime.block_on(async move {
        manager
            .write()
            .await
            .remove_tool(name, &[], TagMatchStrategy::All, true)
            .map_err(|error| error.message().to_string())
    })?;
    if removed.is_none() {
        return Err(format!("registered tool '{name}' not found"));
    }
    Ok(())
}

pub fn list_tools(runtime: &RuntimeInner) -> Vec<String> {
    let manager = Runner::resource_mgr();
    runtime.runtime.block_on(async move {
        let guard = manager.read().await;
        let mut names: Vec<_> = guard.list_tools().into_iter().map(str::to_string).collect();
        names.sort();
        names
    })
}
