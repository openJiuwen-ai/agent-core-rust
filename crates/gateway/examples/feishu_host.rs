//! Host-owned Feishu transport, authorization, Core dependencies and shutdown.
#[path = "support/feishu.rs"]
mod feishu_support;
#[path = "support/host.rs"]
mod host_support;
use openjiuwen_gateway::{
    channel::{
        adapters::feishu::{FeishuAdapter, FeishuReceiveMode},
        ChannelService,
    },
    cron::{schedule_tools, CronConfig, CronService, JobService},
    model::SystemClock,
    store::FileGatewayStore,
    Error, Result,
};
use std::{path::PathBuf, sync::Arc};

#[tokio::main]
async fn main() -> Result<()> {
    let shutdown_after = host_support::shutdown_after("feishu_host")?;
    let feishu = feishu_support::config(true)?;
    let instance = feishu.instance_id.clone();
    let tenant = feishu.tenant_id.clone();
    let owner = feishu_support::owner();
    let receive_mode = feishu.receive_mode;
    let listen = feishu.listen;
    let path = std::env::var_os("JIUWEN_GATEWAY_FILE")
        .or_else(|| std::env::var_os("JIUWEN_ACCESS_FILE"))
        .map(PathBuf::from)
        .map(Ok)
        .unwrap_or_else(FileGatewayStore::default_path)?;
    let state = Arc::new(FileGatewayStore::open_exclusive(&path)?);
    let root = std::path::absolute(
        path.parent()
            .ok_or_else(|| Error::Invalid("state directory missing".into()))?,
    )?;
    let core = host_support::core(root, owner, tenant, instance.clone(), "你是 Jiuwen Core 的飞书助手。以本轮实际工具为准。可创建、查询、修改、暂停、恢复及删除当前聊天的定时任务；修改前先读取当前 revision。创建阶段只保存计划，未来 Cron 独立运行且由 Host 提供 daily_task 示例工具，因此不能因本轮聊天没有 daily_task 就断言定时执行缺少工具。只有实际工具成功才确认操作成功。暂停或删除只影响未来触发，已产生的执行继续。回复简洁，用户要求记住的信息保留在会话中。")?;
    let clock = Arc::new(SystemClock);
    let mut channels = ChannelService::new(state.clone(), core.clone(), clock.clone());
    channels.register(
        instance,
        Arc::new(FeishuAdapter::new(feishu, clock.clone())?),
    )?;
    let jobs = Arc::new(JobService::new(
        state.clone(),
        channels.capabilities(),
        core.clone(),
        clock.clone(),
    ));
    for tool in schedule_tools(jobs) {
        channels.register_run_tool(tool)?;
    }
    let cron = CronService::new(state, core, channels.outbox(), clock, CronConfig::default())?;
    let ready = match receive_mode {
        FeishuReceiveMode::WebSocket => format!(
            "Feishu WebSocket ready; no HTTP listener; state: {}",
            path.display()
        ),
        FeishuReceiveMode::Webhook => format!(
            "Webhook listening at {listen}/feishu/events; state: {}",
            path.display()
        ),
    };
    host_support::serve(channels, cron, ready, shutdown_after).await
}
