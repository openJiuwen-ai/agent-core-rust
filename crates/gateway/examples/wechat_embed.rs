//! Embedding example for JiuwenVA: caller supplies CoreDeps and its Tokio runtime.
//! No environment gateway, model provider, subprocess or runtime is created here.
use openjiuwen_gateway::{
    channel::{
        adapters::wechat::{WechatAdapter, WechatConfig},
        ChannelService,
    },
    core_run::CoreDeps,
    cron::{schedule_tools, CronConfig, CronService, JobService},
    model::Clock,
    store::FileGatewayStore,
    Result,
};
use std::sync::Arc;
pub fn assemble(
    core: CoreDeps,
    store: Arc<FileGatewayStore>,
    config: WechatConfig,
    clock: Arc<dyn Clock>,
) -> Result<(ChannelService, CronService, Arc<WechatAdapter>)> {
    let instance = config.instance_id.clone();
    let adapter = Arc::new(WechatAdapter::new(config, clock.clone())?);
    let mut channels = ChannelService::new(store.clone(), core.clone(), clock.clone());
    channels.register(instance, adapter.clone())?;
    let jobs = Arc::new(JobService::new(
        store.clone(),
        channels.capabilities(),
        core.clone(),
        clock.clone(),
    ));
    for tool in schedule_tools(jobs) {
        channels.register_run_tool(tool)?;
    }
    let cron = CronService::new(store, core, channels.outbox(), clock, CronConfig::default())?;
    Ok((channels, cron, adapter))
}
fn main() {
    println!("Call assemble with the Host's CoreDeps, state path and clock; run setup before starting Channel.");
}
