//! 宿主（plugin_mgr）与 external 插件之间共享的 **C ABI 契约**。
//!
//! # 设计原则
//!
//! - **纯 C ABI**：插件只需导出 `plugin_entry` 一个符号，返回 `*mut PluginHandle`
//! - **跨语言**：Rust / C / C++ 等能产出 C 兼容动态库的语言均可编写插件
//! - **C 头文件镜像**：`include/plugin_sdk.h` 供 C/C++ 插件使用
//!
//! # 生命周期与 SDK 结构对应关系
//!
//! ```text
//! 阶段 3（创建）— plugin_entry 返回 PluginHandle：
//!   meta      → PluginMeta record
//!   instance  → 插件对象字段（Java 里挂在 Plugin 实现类上）
//!   vtable    → ContextEnginePlugin / ToolSearchPlugin 接口方法表
//!   free_string → （Java 无，GC 自动回收）
//!   destroy   → Plugin.close()
//!
//! 阶段 4（调用）— vtable 调用 ≈ interface 方法调用
//! 阶段 5（销毁）— dispose? → destroy → dlclose ≈ close() → classLoader.close()
//! ```
//!
//! # Java 开发者速查
//!
//! | Rust | Java（openjiuwen_java_plugin） |
//! |------|--------------------------------|
//! | `PluginMeta` | `PluginMeta` record |
//! | `PluginKind` | `PluginKind` enum |
//! | `ContextEngineVTable` | `ContextEnginePlugin` interface 的方法表 |
//! | `ContextOutput` | `ContextResult` record（ABI 层用 C 指针，Java 用 String） |
//! | `PluginHandle` | `Plugin` 实例 + 元数据 |
//! | `plugin_entry()` | `PluginFactory.create(PluginContext)` |
//! | `PluginStatus` | 异常或错误码（Java 直接 throw） |
//! | `Option<T>` | `Optional<T>` |
//! | `#[repr(C)] struct` | JNI 布局固定的 native struct |

use std::collections::HashMap;
use std::os::raw::{c_char, c_int, c_void};

use serde::{Deserialize, Serialize};

/// 当前 ABI 版本。修改 `#[repr(C)]` 结构体布局时必须 bump 此值。
///
/// [Java 类比] `PluginMeta.apiVersion()` / `CURRENT_API_VERSION`
///
/// v4：`MemoryVTable` 末尾追加 `configure` / `on_turn_end` / `flush`，并新增
/// [`MemoryHostServices`]（插件回调宿主模型）。
pub const PLUGIN_ABI_VERSION: u32 = 4;

/// 每个 external 插件 dylib **必须**导出的符号名。
///
/// [Java 类比] Java 用 JSON 配置 `factoryClass`；Rust/C ABI 用固定符号名 `plugin_entry`。
pub const PLUGIN_ENTRY_SYMBOL: &[u8] = b"plugin_entry";

/// 插件类别。
///
/// [Java 类比] `org.openjiuwen.plugin.sdk.PluginKind` enum。
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginKind {
    ContextEngine = 1,
    ToolSearch = 2,
    Memory = 3,
}

/// 插件函数返回的状态码。
///
/// [Java 类比] Java 版通常直接 `throw PluginException`；C ABI 不能抛异常，用 int 状态码。
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginStatus {
    Ok = 0,
    InvalidArgument = -1,
    InternalError = -2,
    NotImplemented = -3,
}

/// 插件静态元数据。
///
/// [Java 类比] `PluginMeta` record。差异：Rust ABI 版 name/version 是 `*const c_char` 指针。
#[repr(C)]
pub struct PluginMeta {
    pub abi_version: u32,
    pub kind: u32,
    pub name: *const c_char,
    pub version: *const c_char,
}

/// Context Engine 调用的结构化输出（compact/assemble 的 out 参数）。
///
/// 完整逻辑输出 = `stable_prefix` + `mutable_part`。
///
/// **内存所有权**：每个非 null 字段由**插件分配**，宿主拷贝后必须通过 `free_string` 释放。
#[repr(C)]
#[derive(Default)]
pub struct ContextOutput {
    /// 缓存友好的前缀。字节必须确定性稳定（不能含时间戳/UUID）。
    pub stable_prefix: *mut c_char,
    /// 按调用变化的后缀。
    pub mutable_part: *mut c_char,
    /// 可选指纹；NULL 表示宿主回退到字节比较。
    pub stable_hash: *mut c_char,
}

/// Context-Engine 插件的 vtable（函数指针表）。
///
/// [Java 类比] `ContextEnginePlugin` interface：
///   `compact(String)` / `assemble(String)` → 这里变成 C 函数指针，多传 instance 和 out 参数。
///
/// - 裸 `extern "C" fn` = **必选**方法（编译期保证 vtable 字面量不能缺字段）
/// - `Option<extern "C" fn>` = **可选**方法（≈ Java default method 或 Optional hook）
#[repr(C)]
pub struct ContextEngineVTable {
    pub compact: extern "C" fn(
        instance: *mut c_void,
        input: *const c_char,
        out: *mut ContextOutput,
    ) -> c_int,
    pub assemble: extern "C" fn(
        instance: *mut c_void,
        input: *const c_char,
        out: *mut ContextOutput,
    ) -> c_int,
    /// ABI v3 新增：session 初始化。None/NULL 表示插件不需要 init。
    pub init: Option<
        extern "C" fn(
            instance: *mut c_void,
            session_id: *const c_char,
            model_policy_json: *const c_char,
            user_data_root: *const c_char,
        ) -> c_int,
    >,
    /// 在 destroy 之前释放引擎级资源（DB、缓存等）。None 表示不需要。
    pub dispose: Option<extern "C" fn(instance: *mut c_void)>,
}

/// Tool-Search 插件的 vtable。
#[repr(C)]
pub struct ToolSearchVTable {
    pub tool_search:
        extern "C" fn(instance: *mut c_void, input: *const c_char, out: *mut *mut c_char) -> c_int,
}

/// External memory provider vtable. Payloads are UTF-8 strings allocated by
/// the plugin and released with `PluginHandle::free_string`.
#[repr(C)]
pub struct MemoryVTable {
    pub initialize: Option<
        extern "C" fn(
            instance: *mut c_void,
            user_id: *const c_char,
            scope_id: *const c_char,
            session_id: *const c_char,
        ) -> c_int,
    >,
    pub prefetch:
        extern "C" fn(instance: *mut c_void, query: *const c_char, out: *mut *mut c_char) -> c_int,
    pub sync_turn: extern "C" fn(
        instance: *mut c_void,
        user_msg: *const c_char,
        assistant_msg: *const c_char,
    ) -> c_int,
    pub handle_tool_call: extern "C" fn(
        instance: *mut c_void,
        tool_name: *const c_char,
        args_json: *const c_char,
        out: *mut *mut c_char,
    ) -> c_int,
    pub tool_schemas: extern "C" fn(instance: *mut c_void, out: *mut *mut c_char) -> c_int,
    pub dispose: Option<extern "C" fn(instance: *mut c_void)>,

    // ── v4 追加：全部可选，NULL = 插件不需要（宿主按 v3 行为走）──
    /// 装配。`config_json` = `{"data_root", "chat"?, "embed"?, "config"}`；
    /// `services` 为宿主回调表（host 档用），**宿主保证它活到插件 `destroy` 之后**。
    pub configure: Option<
        extern "C" fn(
            instance: *mut c_void,
            config_json: *const c_char,
            services: *const MemoryHostServices,
        ) -> c_int,
    >,
    /// 交一圈内容。入 `{"ctx": {...}, "turn": {"assistant_text", "tool_results"}}`；
    /// `out` 可不写（保持 NULL）。
    pub on_turn_end: Option<
        extern "C" fn(instance: *mut c_void, input_json: *const c_char, out: *mut *mut c_char)
            -> c_int,
    >,
    /// 等后台写入落盘。入 `{}`，出 `{"flushed", "dropped", "elapsed_ms"}`。
    pub flush: Option<
        extern "C" fn(instance: *mut c_void, input_json: *const c_char, out: *mut *mut c_char)
            -> c_int,
    >,
}

/// 宿主回调表（ABI v4）：插件 → 宿主方向，host 档用来借宿主的模型。
///
/// **线程约束**：插件只能在**非 tokio 工作线程**上调用 `complete` / `embed`
/// （宿主内部要 `block_on` 异步模型）。宿主对插件的 C 调用都放在
/// `spawn_blocking` 里，插件自建的后台线程也满足这一条；违反时回调返回
/// `InternalError` 而不是 panic。
#[repr(C)]
pub struct MemoryHostServices {
    /// 宿主私有指针，插件原样传回。
    pub host_ctx: *mut c_void,
    /// 对话补全。入 `{"purpose", "messages": [{"role","content"}]}`，出 `{"text"}`。
    /// NULL = 宿主不提供；某用途没有模型时返回 `NotImplemented`。
    pub complete: Option<
        extern "C" fn(host_ctx: *mut c_void, request_json: *const c_char, out: *mut *mut c_char)
            -> c_int,
    >,
    /// 向量化。入 `{"texts": [...]}`，出 `{"vectors": [[...]], "dimension"}`。
    pub embed: Option<
        extern "C" fn(host_ctx: *mut c_void, request_json: *const c_char, out: *mut *mut c_char)
            -> c_int,
    >,
    /// 释放宿主分配的 `out` 字符串。**不能用插件自己的 `free_string`。**
    pub free_string: extern "C" fn(s: *mut c_char),
}

/// 插件顶层句柄（`plugin_entry` 的返回值）。
///
/// [Java 类比] 把 Java 里分散的东西打包成一个 C struct：
///   - `meta` + `instance` ≈ `Plugin` 对象
///   - `vtable` ≈ interface 的 virtual 方法表
///   - `free_string` ≈ （无，Java GC）
///   - `destroy` ≈ `Plugin.close()`
#[repr(C)]
pub struct PluginHandle {
    pub meta: PluginMeta,
    /// 不透明实例指针。宿主不能解引用，只能原样传回 vtable 回调。
    /// [Java 类比] 插件实现类的 `this` 指针。
    pub instance: *mut c_void,
    pub vtable: *const c_void,
    pub free_string: extern "C" fn(s: *mut c_char),
    pub destroy: extern "C" fn(handle: *mut PluginHandle),
}

/// `plugin_entry` 的函数签名 — 每个 external 插件必须导出。
pub type PluginEntryFn = unsafe extern "C" fn() -> *mut PluginHandle;

/// 传给插件 init 的模型策略快照（JSON 序列化后跨 C ABI 边界）。
///
/// [Java 类比] 宿主在 `PluginContext` 里携带的 model policy 配置对象。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelPolicySnapshot {
    pub provider: String,
    pub model_id: String,
    pub api: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(default)]
    pub supports_images: bool,
    #[serde(default)]
    pub reasoning: bool,
    #[serde(default)]
    pub context_window: u64,
    #[serde(default)]
    pub max_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<HashMap<String, String>>,
}
