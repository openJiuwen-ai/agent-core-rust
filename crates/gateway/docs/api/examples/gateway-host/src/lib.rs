//! Current public API only: Host owns dependencies, supervision and shutdown.
use openjiuwen_gateway::{
    channel::{ChannelAdapter, ChannelService},
    core_run::CoreDeps,
    cron::{schedule_tools, CronConfig, CronService, JobService},
    model::SystemClock,
    store::FileGatewayStore,
    Error, Result,
};
use std::{future::Future, path::Path, sync::Arc, time::Duration};
use tokio::time::Instant;

/// `adapter` must already be configured/authorized. The Host supplies its
/// existing Core dependencies and an explicit stop future (e.g. Ctrl+C).
/// Runs inside the caller's Tokio runtime; does not create a process or runtime.
pub async fn serve(
    core: CoreDeps,
    state_file: &Path,
    instance_id: &str,
    adapter: Arc<dyn ChannelAdapter>,
    stop: impl Future<Output = Result<()>>,
) -> Result<()> {
    let store = Arc::new(FileGatewayStore::open_exclusive(state_file)?);
    let clock = Arc::new(SystemClock);
    let mut channels = ChannelService::new(store.clone(), core.clone(), clock.clone());
    channels.register(instance_id, adapter)?;
    let jobs = Arc::new(JobService::new(
        store.clone(),
        channels.capabilities(),
        core.clone(),
        clock.clone(),
    ));
    // Registering tools is separate from granting them through GatewayPolicy.
    for tool in schedule_tools(jobs) {
        channels.register_run_tool(tool)?;
    }
    let cron = CronService::new(
        store.clone(),
        core,
        channels.outbox(),
        clock,
        CronConfig::default(),
    )?;
    // Recover both domains before accepting new traffic. start() also reconciles.
    channels.reconcile()?;
    cron.reconcile()?;
    let mut channel = channels.start().await?;
    let mut cron = match cron.start().await {
        Ok(handle) => handle,
        Err(start_error) => {
            let cleanup = channel.shutdown(Duration::from_secs(10)).await;
            return match cleanup {
                Ok(()) => Err(start_error),
                Err(cleanup_error) => Err(Error::Service(format!(
                    "Cron startup failed: {start_error}; Channel cleanup failed: {cleanup_error}"
                ))),
            };
        }
    };
    println!("Gateway ready: Channel + Cron started; model/message delivery not yet verified.");
    let outcome = tokio::select! {
        result = stop => result,
        result = channel.wait_terminated() => result,
        result = cron.wait_terminated() => result,
    };
    channel.stop_ingress();
    cron.stop_triggers();
    channel.stop_runs();
    cron.stop_runs();
    let deadline = Instant::now() + Duration::from_secs(15);
    // Await every cleanup step before combining errors. One shared deadline.
    let ingress = channel.drain_ingress(deadline).await;
    let chat = channel.drain_runs(deadline).await;
    let scheduled = cron.drain_runs(deadline).await;
    let outbound = channel.drain_outbound(deadline).await;
    println!(
        "Gateway drained: ingress={}, chat={}, cron={}, outbound={}",
        ingress.is_ok(),
        chat.is_ok(),
        scheduled.is_ok(),
        outbound.is_ok()
    );
    outcome.and(ingress).and(chat).and(scheduled).and(outbound)
}
