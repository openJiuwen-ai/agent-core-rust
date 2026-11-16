//! `OpenJiuwenWechat` 不透明句柄：runtime + adapter + store + service 槽位
//! （方案 §六-2 / §六-6 / §六-7）。
//!
//! - 本 crate 持有自己的 multi_thread runtime，所有 async 调用 `block_on`，
//!   切片等待用 `runtime.block_on(tokio::time::timeout(..))`。
//!   不复用 `openjiuwen-capi` 的 shared_runtime——本 crate 不依赖 capi/core。
//! - `ChannelService::start(self)` 消费自身且 `ChannelHandle` 用完即弃，所以
//!   长期持有 `Arc<WechatAdapter>` + `Arc<FileGatewayStore>` + `GatewayDeps`，
//!   每次 `start` 重建 `ChannelService` 再 `register`。
//! - 异步 `start`（timeout_ms == 0）的失败原因写入 `last_error` 槽，
//!   由 `status` 读出。

use openjiuwen_gateway::{
    channel::{
        adapters::wechat::{WechatAdapter, WechatConfig},
        ChannelAdapter, ChannelHandle, ChannelService,
    },
    deps::GatewayDeps,
    model::{Clock, SystemClock},
    store::FileGatewayStore,
};
use std::sync::{Arc, Mutex};

pub(crate) struct WechatInstance {
    pub runtime: tokio::runtime::Runtime,
    pub adapter: Arc<WechatAdapter>,
    /// 同一 adapter 的 trait 对象视图，供 `ChannelService::register` 使用。
    pub adapter_dyn: Arc<dyn ChannelAdapter>,
    pub store: Arc<FileGatewayStore>,
    pub deps: GatewayDeps,
    pub clock: Arc<dyn Clock>,
    pub instance_id: String,
    pub running: Mutex<Option<ChannelHandle>>,
    /// 异步 start 的失败原因；`status` 读出后不清空（直到下一次 start）。
    pub last_error: Mutex<Option<String>>,
}

impl WechatInstance {
    pub fn new(
        state_dir: String,
        instance_id: String,
        store_path: String,
        api_base: Option<String>,
        poll_timeout_secs: u64,
        context_max_age_secs: u64,
        delivery_ttl_secs: u64,
        messages_per_inbound: u32,
    ) -> openjiuwen_gateway::Result<Self> {
        let mut config = WechatConfig::new(state_dir);
        config.instance_id = instance_id.clone();
        if let Some(base) = api_base {
            config.api_base = base;
        }
        config.poll_timeout_secs = poll_timeout_secs;
        config.context_max_age_secs = context_max_age_secs;
        config.delivery_ttl_secs = delivery_ttl_secs;
        config.messages_per_inbound = messages_per_inbound;
        let adapter = Arc::new(WechatAdapter::new(
            config,
            Arc::new(SystemClock) as Arc<dyn Clock>,
        )?);
        let store = Arc::new(FileGatewayStore::open_exclusive(&store_path)?);
        let deps = GatewayDeps::new(Arc::new(crate::policy::AllowAllPolicy));
        let adapter_dyn: Arc<dyn ChannelAdapter> = adapter.clone();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| openjiuwen_gateway::Error::Service(format!("tokio runtime: {e}")))?;
        Ok(Self {
            runtime,
            adapter,
            adapter_dyn,
            store,
            deps,
            clock: Arc::new(SystemClock),
            instance_id,
            running: Mutex::new(None),
            last_error: Mutex::new(None),
        })
    }

    /// 每次入站操作前重建 `ChannelService`（start 消费自身）。
    pub fn rebuild_service(&self) -> openjiuwen_gateway::Result<ChannelService> {
        let mut service = ChannelService::new(self.store.clone(), self.deps.clone(), self.clock.clone());
        service.register(self.instance_id.clone(), self.adapter_dyn.clone())?;
        Ok(service)
    }

    pub fn set_last_error(&self, msg: Option<String>) {
        *self.last_error.lock().expect("last_error lock") = msg;
    }

    pub fn take_last_error(&self) -> Option<String> {
        self.last_error.lock().expect("last_error lock").take()
    }
}
