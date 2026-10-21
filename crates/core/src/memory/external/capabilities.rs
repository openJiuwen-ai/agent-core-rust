//! 宿主能给记忆引擎的一切**进程级**资源（方案《jiuwen-memory-PC迁移与jiuwen-core适配-最小成本方案》§3 C1）。
//!
//! 与 [`super::ProviderCallContext`] 的分工：
//!
//! | | 什么时候给 | 变不变 |
//! |---|---|---|
//! | [`HostCapabilities`] | 注册 rail 之前，`MemoryProvider::bind` 一次 | 进程内不变 |
//! | [`ProviderCallContext`](super::ProviderCallContext) | 每次 provider 调用 | 每会话/每轮变 |
//!
//! # 为什么需要它
//!
//! 现有 `MemoryProvider` 的六个缺口（见 `jiuwen-core-记忆接口适配设计.md`）里，
//! 三个是同一个根因 —— `ProviderCallContext` 太窄，只装得下三个 id：
//!
//! - **G1** 拿不到落盘根目录 ⇒ 引擎打不开存储；
//! - **G2** 拿不到模型策略 ⇒ 抽取 / 重排 / 整理都跑不了；
//! - **G3** 没有装配入口 ⇒ 存储后端、配置无处注入。
//!
//! 解法不是往每次调用里塞更多参数，而是引入这个**进程级**绑定对象：
//! `bind` 装配一次，`initialize` / `on_session_start` 只负责会话身份。
//!
//! # 归属边界
//!
//! 宿主决定**用哪个**，引擎决定**怎么用**：
//!
//! - 模型：宿主持有凭据并真正发请求；引擎只拿到 [`MemoryModelPolicy`]（**无凭据**）。
//! - 存储：宿主给落盘根，可选给一个数据库句柄；引擎只管自己的表结构与文件格式。
//! - 配置：宿主提供 `memory.*` 键的只读快照；引擎不读宿主配置文件。
//!
//! # 与上游 ABI 的关系
//!
//! TaiChu 的 `BuiltinPlugin::init(session_id, model_policy, user_data_root)` 已经给了
//! data_root + model_policy 这两样（正是这里缺的），但**生命周期模型不同**——
//! TaiChu 是 session-scoped，这里是进程级。能复用"给了什么"，不能复用"什么时候给"。
//! `plugin::plugin_sdk::ModelPolicySnapshot` 是 [`MemoryModelPolicy`] 的 ABI 投影，
//! 带 `api_key` / `headers`；转成本类型时这些字段被显式丢弃。

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use crate::common::exception::BaseError;

/// 宿主管理的数据库句柄。
///
/// **引擎不自己连库**：它只发 SQL，连接、事务、凭据都归宿主。这也是 TaiChu
/// `PluginHostServices::database()`（ArkData）能被复用的形状。
///
/// # 为什么参数用 `serde_json::Value`
///
/// 上游 `PluginDatabase` 有自己的 `PluginDatabaseValue` / `PluginDatabaseStatement` /
/// `PluginDatabaseRow` / `PluginDatabaseError` 四个 DTO。在 `crate::memory` 里再镜像
/// 一遍会让本模块多出 4 个类型，而方案要求"最小成本"。这里改用 `Value`
/// （`Null` / `Number` / `String` / 数组表示 `Blob`），**只新增本 trait 一个类型**，
/// 桥接成本落在适配器一侧的一次转换。
///
/// 参数与返回行的约定：
///
/// - 参数：`Value::Null` → SQL NULL，`Value::Number` → 数值，`Value::String` → TEXT，
///   其它（如 `Array`）由实现自行决定编码；
/// - 返回行：按 SELECT 的列序，一行的每个元素对应一列。
pub trait HostDatabase: Send + Sync {
    /// 执行插件自有 DDL / DML，返回受影响行数。
    fn execute(&self, sql: &str, params: &[Value]) -> Result<u64, BaseError>;

    /// 执行插件自有 SELECT，返回位置化的行。
    fn query(&self, sql: &str, params: &[Value]) -> Result<Vec<Vec<Value>>, BaseError>;

    /// 在同一连接上原子执行多条语句。
    fn execute_transaction(&self, statements: &[(String, Vec<Value>)]) -> Result<(), BaseError>;
}

/// 宿主模型的策略描述。**只描述，不含凭据。**
///
/// 真正的调用走适配器注入的模型调用器；凭据、网关 `headers`、HTTP 栈都留在宿主。
/// 这是"引擎里没有 `api_key`"这条边界在类型上的落点 —— 不是靠约定，是靠**字段不存在**。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryModelPolicy {
    /// 提供者标识（如 `csi.ai`）。
    pub provider: String,
    /// 提供者侧模型 id。
    pub model_id: String,
    /// 线协议名（`openai-chat` / `llmrouter-http-chat` / …）。
    pub api: String,
    /// 该端点是否接受图片输入；运行期据此决定要不要走多模态路径。
    pub supports_images: bool,
    /// 上下文窗口（token）。
    pub context_window: u64,
    /// 单次调用最大输出（token）。
    pub max_tokens: u64,
}

/// 宿主能给引擎的**全部**进程级资源。
///
/// 所有字段都可缺省 —— 缺省时引擎按自身的降级规则跑，不报错：
///
/// - `data_root` 为空 ⇒ 引擎禁用持久化（fail-fast 的 `NotConfigured` 在会话级判定）；
/// - `model` 为空 ⇒ 需要模型的路径（抽取 / 重排 / 整理）自动降级；
/// - `database` 为空 ⇒ 引擎落 `data_root` 下的文件；
/// - `config` 为空 ⇒ 需要必填键的路径报配置错误（既有语义：不静默回落）。
#[derive(Clone, Default)]
pub struct HostCapabilities {
    /// 该用户的落盘根目录。宿主按用户划分，不同用户给不同目录 ⇒ 天然隔离。
    pub data_root: Option<PathBuf>,

    /// 本进程默认的模型策略。会话级覆盖走
    /// [`ProviderCallContext::model`](super::ProviderCallContext::model)。
    pub model: Option<MemoryModelPolicy>,

    /// 宿主管理的数据库句柄。**给了就用它，没给就落 `data_root` 下的文件。**
    ///
    /// TaiChu 侧对应 `PluginHostServices::database()`（ArkData）；
    /// jiuwen-core 侧第一版通常为 `None`（纯文件后端）—— `crate::store::db` 的面
    /// 是 `pub(crate)`，外部引擎拿不到，见方案 §7 R9。
    pub database: Option<Arc<dyn HostDatabase>>,

    /// 运行期配置键的只读快照（`memory.*` 命名空间）。
    /// 引擎不再自己去读宿主的配置文件。
    pub config: BTreeMap<String, Value>,
}

impl HostCapabilities {
    /// 全都缺省 —— 引擎按自身的降级规则跑。
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置落盘根目录。
    pub fn with_data_root(mut self, data_root: impl Into<PathBuf>) -> Self {
        self.data_root = Some(data_root.into());
        self
    }

    /// 设置进程级模型策略。
    pub fn with_model(mut self, model: MemoryModelPolicy) -> Self {
        self.model = Some(model);
        self
    }

    /// 设置数据库句柄。
    pub fn with_database(mut self, database: Arc<dyn HostDatabase>) -> Self {
        self.database = Some(database);
        self
    }

    /// 设置配置快照。
    pub fn with_config(mut self, config: BTreeMap<String, Value>) -> Self {
        self.config = config;
        self
    }
}

impl std::fmt::Debug for HostCapabilities {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // `Arc<dyn HostDatabase>` 不是 Debug；手写实现以免给 trait 加重约束。
        f.debug_struct("HostCapabilities")
            .field("data_root", &self.data_root)
            .field("model", &self.model)
            .field("database", &self.database.as_ref().map(|_| "<host db>"))
            .field("config_keys", &self.config.keys().collect::<Vec<_>>())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_all_absent() {
        let caps = HostCapabilities::new();
        assert!(caps.data_root.is_none());
        assert!(caps.model.is_none());
        assert!(caps.database.is_none());
        assert!(caps.config.is_empty());
    }

    #[test]
    fn builders_set_each_slot() {
        let caps = HostCapabilities::new()
            .with_data_root("/tmp/u1")
            .with_model(MemoryModelPolicy {
                provider: "p".into(),
                model_id: "m".into(),
                api: "openai-chat".into(),
                supports_images: false,
                context_window: 128_000,
                max_tokens: 2048,
            })
            .with_config(BTreeMap::from([("memory.topic_loom.enabled".into(), Value::Bool(true))]));
        assert_eq!(caps.data_root.as_deref(), Some(std::path::Path::new("/tmp/u1")));
        assert_eq!(caps.model.as_ref().unwrap().model_id, "m");
        assert_eq!(caps.config.len(), 1);
    }

    #[test]
    fn model_policy_has_no_credential_fields() {
        // 这条用例是"凭据不进引擎"的类型级守卫：结构体一旦加了 api_key /
        // base_url / headers，下面的构造就会失败，评审因此看得见。
        let policy = MemoryModelPolicy {
            provider: "prov".into(),
            model_id: "model".into(),
            api: "api".into(),
            supports_images: true,
            context_window: 1,
            max_tokens: 1,
        };
        assert_eq!(policy.provider, "prov");
        assert_eq!(policy.api, "api");
    }

    #[test]
    fn debug_does_not_leak_config_values() {
        let caps = HostCapabilities::new().with_config(BTreeMap::from([(
            "memory.secret".into(),
            Value::String("top-secret".into()),
        )]));
        let rendered = format!("{caps:?}");
        assert!(rendered.contains("memory.secret"), "键名应可见：{rendered}");
        assert!(!rendered.contains("top-secret"), "值不应进日志：{rendered}");
    }
}
