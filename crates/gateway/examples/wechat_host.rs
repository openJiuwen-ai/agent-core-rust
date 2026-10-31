//! WeChat Host example. Models, tools, policy and lifecycle remain Host-owned.
#[path = "support/host.rs"]
mod host_support;
use openjiuwen_gateway::{
    channel::{
        adapters::wechat::{WechatAdapter, WechatConfig},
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
    let shutdown_after = host_support::shutdown_after("wechat_host")?;
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .ok_or_else(|| Error::Invalid("provide WECHAT_STATE_DIR or a user home".into()))?;
    let dir = std::env::var_os("WECHAT_STATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(home).join(".jiuwen-core/wechat/default"));
    let mut config = WechatConfig::new(std::path::absolute(dir)?);
    config.instance_id = std::env::var("WECHAT_INSTANCE_ID").unwrap_or_else(|_| "wechat".into());
    let instance = config.instance_id.clone();
    let default_gateway_path = config.state_dir.join("cron_jobs.json");
    let adapter = Arc::new(WechatAdapter::new(config, Arc::new(SystemClock))?);
    let account = adapter
        .account_info()?
        .filter(|a| !a.needs_login)
        .ok_or_else(|| Error::Denied("run wechat_setup and scan first".into()))?;
    let tenant = account.bot_id;
    let owner = std::env::var("JIUWEN_OWNER").unwrap_or_else(|_| "local".into());
    let path = std::env::var_os("JIUWEN_GATEWAY_FILE")
        .or_else(|| std::env::var_os("JIUWEN_ACCESS_FILE"))
        .map(PathBuf::from)
        .map(Ok)
        .unwrap_or_else(|| Ok::<_, Error>(default_gateway_path))?;
    let state = Arc::new(FileGatewayStore::open_exclusive(&path)?);
    let root = std::path::absolute(
        path.parent()
            .ok_or_else(|| Error::Invalid("state directory missing".into()))?,
    )?;
    let core = host_support::core(root, owner, tenant, instance.clone(), "你是 Jiuwen Core 的微信助手。以本轮实际工具为准。可创建、查询、修改、暂停、恢复及删除当前聊天的定时任务；修改前先读取当前 revision。创建阶段只保存计划，未来 Cron 独立运行且由 Host 提供 daily_task 示例工具，因此不能因本轮聊天没有 daily_task 就断言定时执行缺少工具。只有实际工具成功才确认操作成功。暂停或删除只影响未来触发，已产生的执行继续。微信推送依赖有效会话上下文，任务完成不保证随时送达。回复简洁，用户要求记住的信息保留在会话中。")?;
    let clock = Arc::new(SystemClock);
    let mut channels = ChannelService::new(state.clone(), core.clone(), clock.clone());
    channels.register(instance, adapter)?;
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
    let ready = format!(
        "WeChat long polling ready; no HTTP listener; state: {}",
        path.display()
    );
    host_support::serve(channels, cron, ready, shutdown_after).await
}
