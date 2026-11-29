//! 由 Java 独立持有的长期记忆句柄；Agent 另外保留各自的 Arc 引用。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use jni::objects::{JClass, JString};
use jni::sys::{jint, jstring};
use jni::JNIEnv;
use openjiuwen_core::common::exception::{build_error, BaseError};
use openjiuwen_core::memory::long_term::{
    LongTermMemory, MemoryScopeConfig, MemoryType, RecentMessagesRequest, UpdateMemRequest,
    UserMemPageRequest, VariableNames,
};
use openjiuwen_core::memory::long_term_memory_contract::{
    AddMessagesRequest, AgentMemoryConfig, MemorySearchRequest,
};
use openjiuwen_core::models::BaseMessage;
use openjiuwen_core::models::{Model, ModelClientConfig, ModelRequestConfig};
use serde_json::{json, Value};

use crate::agent_memory::{
    collect_secrets, config_error, extract_fast_path_dictionary, redact, response, search_memory,
    MemoryConfig,
};

const CLASS_PATH: &str = "com/openjiuwen/memory/JniLongTermMemory";

#[derive(Clone)]
pub(crate) struct MemoryHandle {
    pub(crate) engine: Arc<LongTermMemory>,
    pub(crate) vector_enabled: bool,
    pub(crate) secrets: Vec<String>,
}

static MEMORIES: OnceLock<Mutex<HashMap<String, MemoryHandle>>> = OnceLock::new();

fn registry() -> &'static Mutex<HashMap<String, MemoryHandle>> {
    MEMORIES.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 宿主模式注册入口：把外部构造好的引擎（`with_host_storage` 的产物）
/// 装入句柄表。与 `register_memory` 共用同一张表，所有 operate/read
/// 路径对两种模式无差别。
pub(crate) fn register_engine(engine: Arc<LongTermMemory>) -> Result<String, BaseError> {
    register_memory(MemoryHandle {
        engine,
        vector_enabled: true,
        secrets: Vec::new(),
    })
}

fn register_memory(memory: MemoryHandle) -> Result<String, BaseError> {
    let id = uuid::Uuid::new_v4().to_string();
    registry()
        .lock()
        .map_err(|_| config_error("Memory registry unavailable"))?
        .insert(id.clone(), memory);
    Ok(id)
}

pub(crate) fn get_memory(id: &str) -> Result<MemoryHandle, BaseError> {
    registry()
        .lock()
        .map_err(|_| config_error("Memory registry unavailable"))?
        .get(id)
        .cloned()
        .ok_or_else(|| config_error("LongTermMemory has been closed or does not exist"))
}

fn remove_memory(id: &str) -> Result<bool, BaseError> {
    // 这里只释放 Java 宿主的所有权；已装配的 Agent 自己持有 Arc，继续可用。
    Ok(registry()
        .lock()
        .map_err(|_| config_error("Memory registry unavailable"))?
        .remove(id)
        .is_some())
}

// ---- 跨 .so Arc 桥：引擎借用侧表 -------------------------------------------
//
// `engineInfo(id)` 导出的裸 `Arc` 指针为「借用」语义：引用计数 +1 由本侧表统一
// 记账，同一 memory_id 重复导出返回**同一指针**（幂等，不叠加计数）。`destroy(id)`
// 先释放在册借用再移除句柄；core AAR 侧（`crates/ffi/jni` 的 react_memory_rail）
// attach 时 `from_raw → clone 给 rail → into_raw` 原样归还——一次借用可服务多次
// attach（多 Agent 共享同一 memory），计数守恒，rail 持有自己的独立引用。
//
// 锁序约定：所有同时触及本表与句柄表的路径一律「先借表后句柄表」
// （BORROWS → MEMORIES），与 destroy 路径保持一致，避免交叉死锁。
static ENGINE_BORROWS: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();

fn borrow_registry() -> &'static Mutex<HashMap<String, usize>> {
    ENGINE_BORROWS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 取（或复用）指定句柄的在册借用指针，连同 vector 开关一并返回。
fn borrow_engine_ptr(id: &str) -> Result<(usize, bool), BaseError> {
    // 先锁借表：保证「新建在册借用」与 destroy 的「释放在册借用」互斥，
    // 不存在「借用登记成功但句柄已销毁」的悬垂窗口。
    let mut borrows = borrow_registry()
        .lock()
        .map_err(|_| config_error("Engine borrow registry unavailable"))?;
    let handle = get_memory(id)?;
    let vector_enabled = handle.vector_enabled;
    let ptr = match borrows.get(id) {
        Some(existing) => *existing,
        None => {
            // handle 是句柄表条目的克隆（计数 +1）；into_raw 把这份 +1 转为
            // 在册借用裸指针，由本侧表托管（destroy 时统一归还）。
            let ptr = Arc::into_raw(handle.engine) as usize;
            borrows.insert(id.to_owned(), ptr);
            ptr
        }
    };
    Ok((ptr, vector_enabled))
}

/// 释放在册借用（destroy 路径专用）：`from_raw + drop` 使计数 -1。
/// 无在册借用时为幂等 no-op；rail 自持的独立引用不受影响。
fn release_borrow(id: &str) {
    let Some(ptr) = borrow_registry()
        .lock()
        .ok()
        .and_then(|mut borrows| borrows.remove(id))
    else {
        return;
    };
    // 安全性：ptr 必来自本表的 into_raw（计数 +1），from_raw 恢复并 drop 即归还。
    unsafe { drop(Arc::from_raw(ptr as *const LongTermMemory)) };
}

/// 生成跨 .so 桥装配所需的引擎信息快照（借用指针 + vector 开关 + 构建指纹）。
///
/// `engine_ptr` 用十进制字符串承载：杜绝任何中间层（如把 JSON 数字按 double
/// 解析的实现）引入的精度歧义。`build_id` 与 core AAR 内嵌指纹比对，不一致时
/// 对方拒绝装配——见 crates/ffi/jni 与本 crate 的 build.rs。
fn engine_info(id: &str) -> Result<Value, BaseError> {
    let (ptr, vector_enabled) = borrow_engine_ptr(id)?;
    Ok(json!({
        "engine_ptr": ptr.to_string(),
        "vector_enabled": vector_enabled,
        "build_id": env!("OPENJIUWEN_CORE_BUILD_ID"),
        "core_version": env!("CARGO_PKG_VERSION"),
    }))
}

async fn create_memory(
    client_raw: &str,
    request_raw: &str,
    memory_raw: &str,
) -> Result<Value, BaseError> {
    let client_value: Value = serde_json::from_str(client_raw)
        .map_err(|_| config_error("Invalid memory model client JSON"))?;
    let request_value: Value = serde_json::from_str(request_raw)
        .map_err(|_| config_error("Invalid memory model request JSON"))?;
    let mut memory_value: Value = serde_json::from_str(memory_raw)
        .map_err(|_| config_error("Invalid memory configuration JSON"))?;
    let mut secrets = Vec::new();
    for value in [&client_value, &request_value, &memory_value] {
        collect_secrets(value, &mut secrets);
    }
    let result = async {
        let client: ModelClientConfig = serde_json::from_value(client_value)
            .map_err(|_| config_error("Invalid memory model client configuration"))?;
        let request: ModelRequestConfig = serde_json::from_value(request_value)
            .map_err(|_| config_error("Invalid memory model request configuration"))?;
        // 词典子树在整包反序列化前摘出：serde 通道会对 40KB 级词典做
        // 二次树重建（构造期 native 堆瞬态峰值来源），collect_secrets 已
        // 在完整树上完成遍历，此后整树不再需要词典数据。
        let dictionary_value = extract_fast_path_dictionary(&mut memory_value);
        let config: MemoryConfig = serde_json::from_value(memory_value)
            .map_err(|_| config_error("Invalid memory configuration fields"))?;
        let vector_enabled = config.vector_enabled();
        // 跨 .so 双 tokio 桥：引擎可能经 core AAR 的 rail 用另一份 tokio poll，
        // 其内部网络调用必须回归本 AAR 的归属运行时——创建期正处
        // TOKIO_RUNTIME.block_on 上下文内，在此把模型客户端钉扎到该 runtime。
        let engine = config
            .build(
                Model::new(client, Some(request))?.pin_client_to_current_runtime()?,
                dictionary_value,
            )
            .await?;
        let memory_id = register_memory(MemoryHandle {
            engine,
            vector_enabled,
            secrets: secrets.clone(),
        })?;
        Ok(json!({"status":"ok", "memory_id":memory_id}))
    }
    .await;
    result
        .map_err(|error: BaseError| build_error(error.status(), redact(error.message(), &secrets)))
}

fn required_string(
    object: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<String, BaseError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(ToOwned::to_owned)
        .ok_or_else(|| config_error(format!("Memory operation requires {key}")))
}

fn required_scope(object: &serde_json::Map<String, Value>) -> Result<String, BaseError> {
    let scope_id = required_string(object, "scope_id")?;
    if !LongTermMemory::validate_id(&scope_id) {
        return Err(config_error("Invalid scope_id format"));
    }
    Ok(scope_id)
}

// 仅缺省字段使用默认值；显式传入错误类型不能被静默替换。
fn optional_i64(
    object: &serde_json::Map<String, Value>,
    key: &str,
    default: i64,
    min: i64,
    max: i64,
) -> Result<i64, BaseError> {
    let value = match object.get(key) {
        None => default,
        Some(value) => value
            .as_i64()
            .ok_or_else(|| config_error(format!("{key} must be an integer")))?,
    };
    if !(min..=max).contains(&value) {
        return Err(config_error(format!("{key} must be in {min}..={max}")));
    }
    Ok(value)
}

fn optional_f64(
    object: &serde_json::Map<String, Value>,
    key: &str,
    default: f64,
) -> Result<f64, BaseError> {
    let value = match object.get(key) {
        None => default,
        Some(value) => value
            .as_f64()
            .ok_or_else(|| config_error(format!("{key} must be a finite number")))?,
    };
    if !value.is_finite() {
        return Err(config_error(format!("{key} must be a finite number")));
    }
    Ok(value)
}

fn redact_scope_config(mut value: Value) -> Value {
    fn redact(value: &mut Value) {
        match value {
            Value::Object(object) => {
                for key in ["api_key", "apiKey", "authorization", "Authorization"] {
                    object.remove(key);
                }
                for child in object.values_mut() {
                    redact(child);
                }
            }
            Value::Array(values) => {
                for child in values {
                    redact(child);
                }
            }
            _ => {}
        }
    }
    redact(&mut value);
    value
}

async fn operate_memory(
    memory: &LongTermMemory,
    vector_memory_enabled: bool,
    operation_raw: &str,
) -> Result<Value, BaseError> {
    let operation: Value = serde_json::from_str(operation_raw)
        .map_err(|_| config_error("Invalid memory operation JSON"))?;
    let object = operation
        .as_object()
        .ok_or_else(|| config_error("Memory operation must be a JSON object"))?;
    let name = object
        .get("operation")
        .or_else(|| object.get("op"))
        .and_then(Value::as_str)
        .ok_or_else(|| config_error("Memory operation requires operation"))?;

    match name {
        "search_user_mem" | "search_user_history_summary" => {
            let query = object
                .get("query")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let user_id = required_string(object, "user_id")?;
            let scope_id = required_scope(object)?;
            let num = optional_i64(object, "num", 10, 1, 1000)?;
            let threshold = optional_f64(object, "threshold", 0.0)?;
            // 无向量服务时也先校验请求，避免空结果掩盖非法参数。
            if !vector_memory_enabled {
                return Ok(Value::Array(Vec::new()));
            }
            let request = MemorySearchRequest {
                query: &query,
                num,
                user_id: &user_id,
                scope_id: &scope_id,
                threshold,
            };
            let results = if name == "search_user_mem" {
                memory.search_user_mem(request).await?
            } else {
                memory.search_user_history_summary(request).await?
            };
            serde_json::to_value(results)
                .map_err(|_| config_error("Failed to serialize memory results"))
        }
        "get_user_mem_by_page" => {
            let user_id = required_string(object, "user_id")?;
            let scope_id = required_scope(object)?;
            let page_size = optional_i64(object, "page_size", 10, 1, 1000)?;
            let page_idx = optional_i64(object, "page_idx", 1, 1, i64::MAX)?;
            if page_size.checked_mul(page_idx - 1).is_none() {
                return Err(config_error("Memory page offset is too large"));
            }
            let memory_type = object
                .get("memory_type")
                .cloned()
                .map(|value| serde_json::from_value::<MemoryType>(value))
                .transpose()
                .map_err(|_| config_error("Invalid memory_type"))?
                .unwrap_or(MemoryType::Unknown);
            let results = memory
                .get_user_mem_by_page(UserMemPageRequest {
                    user_id: &user_id,
                    scope_id: &scope_id,
                    page_size,
                    page_idx,
                    memory_type,
                })
                .await?;
            serde_json::to_value(results)
                .map_err(|_| config_error("Failed to serialize memory results"))
        }
        "user_mem_total_num" => {
            let user_id = required_string(object, "user_id")?;
            let scope_id = required_scope(object)?;
            Ok(json!(memory.user_mem_total_num(&user_id, &scope_id).await?))
        }
        "get_variables" => {
            let user_id = required_string(object, "user_id")?;
            let scope_id = required_scope(object)?;
            let names = object.get("names");
            let result = match names {
                None | Some(Value::Null) => {
                    memory
                        .get_variables(VariableNames::All, &user_id, &scope_id)
                        .await?
                }
                Some(Value::String(name)) => {
                    memory
                        .get_variables(VariableNames::One(name), &user_id, &scope_id)
                        .await?
                }
                Some(Value::Array(values)) => {
                    let names: Vec<String> = values
                        .iter()
                        .map(|value| {
                            value
                                .as_str()
                                .map(ToOwned::to_owned)
                                .ok_or_else(|| config_error("Variable names must be strings"))
                        })
                        .collect::<Result<_, _>>()?;
                    memory
                        .get_variables(VariableNames::Many(&names), &user_id, &scope_id)
                        .await?
                }
                _ => return Err(config_error("Variable names must be a string or array")),
            };
            serde_json::to_value(result)
                .map_err(|_| config_error("Failed to serialize memory result"))
        }
        "update_variables" => {
            let user_id = required_string(object, "user_id")?;
            let scope_id = required_scope(object)?;
            let variables: std::collections::BTreeMap<String, String> = object
                .get("variables")
                .cloned()
                .ok_or_else(|| config_error("Memory operation requires variables"))
                .and_then(|value| {
                    serde_json::from_value(value)
                        .map_err(|_| config_error("variables must be an object of strings"))
                })?;
            memory
                .update_variables(&variables, &user_id, &scope_id)
                .await?;
            Ok(json!({"updated": true}))
        }
        "delete_variables" => {
            let user_id = required_string(object, "user_id")?;
            let scope_id = required_scope(object)?;
            let names: Vec<String> = serde_json::from_value(
                object
                    .get("names")
                    .cloned()
                    .ok_or_else(|| config_error("Memory operation requires names"))?,
            )
            .map_err(|_| config_error("names must be an array of strings"))?;
            Ok(json!({"deleted": memory.delete_variables(&names, &user_id, &scope_id).await?}))
        }
        "update_mem_by_id" => {
            let mem_id = required_string(object, "mem_id")?;
            let memory_text = required_string(object, "memory")?;
            let user_id = required_string(object, "user_id")?;
            let scope_id = required_scope(object)?;
            memory
                .update_mem_by_id(UpdateMemRequest {
                    mem_id: &mem_id,
                    memory: &memory_text,
                    user_id: &user_id,
                    scope_id: &scope_id,
                })
                .await?;
            Ok(json!({"updated": true}))
        }
        "delete_mem_by_id" => {
            let mem_id = required_string(object, "mem_id")?;
            let user_id = required_string(object, "user_id")?;
            let scope_id = required_scope(object)?;
            memory
                .delete_mem_by_id(&mem_id, &user_id, &scope_id)
                .await?;
            Ok(json!({"deleted": true}))
        }
        "delete_mem_by_user_id" => {
            let user_id = required_string(object, "user_id")?;
            let scope_id = required_scope(object)?;
            memory.delete_mem_by_user_id(&user_id, &scope_id).await?;
            Ok(json!({"deleted": true}))
        }
        "delete_mem_by_scope" => {
            let scope_id = required_scope(object)?;
            Ok(json!({"deleted": memory.delete_mem_by_scope(&scope_id).await?}))
        }
        "get_recent_messages" => {
            let user_id = required_string(object, "user_id")?;
            let scope_id = required_scope(object)?;
            let session_id = required_string(object, "session_id")?;
            let num = optional_i64(object, "num", 10, 1, 1000)?;
            let results = memory
                .get_recent_messages(RecentMessagesRequest {
                    user_id: &user_id,
                    scope_id: &scope_id,
                    session_id: &session_id,
                    num,
                })
                .await?;
            serde_json::to_value(results)
                .map_err(|_| config_error("Failed to serialize memory results"))
        }
        "delete_messages_by_user_and_scope" => {
            let user_id = required_string(object, "user_id")?;
            let scope_id = required_scope(object)?;
            memory
                .delete_messages_by_user_and_scope(&user_id, &scope_id)
                .await?;
            Ok(json!({"deleted": true}))
        }
        "set_scope_config" => {
            let scope_id = required_scope(object)?;
            let config: MemoryScopeConfig = serde_json::from_value(
                object
                    .get("config")
                    .cloned()
                    .ok_or_else(|| config_error("Memory operation requires config"))?,
            )
            .map_err(|_| config_error("Invalid scope configuration"))?;
            Ok(json!({"updated": memory.set_scope_config(&scope_id, &config).await?}))
        }
        "get_scope_config" => {
            let scope_id = required_scope(object)?;
            let config = memory.get_scope_config(&scope_id).await?;
            Ok(redact_scope_config(serde_json::to_value(config).map_err(
                |_| config_error("Failed to serialize scope configuration"),
            )?))
        }
        "delete_scope_config" => {
            let scope_id = required_scope(object)?;
            Ok(json!({"deleted": memory.delete_scope_config(&scope_id).await?}))
        }
        "add_messages_full" => {
            let messages: Vec<BaseMessage> = serde_json::from_value(
                object
                    .get("messages")
                    .cloned()
                    .ok_or_else(|| config_error("Memory operation requires messages"))?,
            )
            .map_err(|_| config_error("Invalid messages"))?;
            let agent_config: AgentMemoryConfig = object
                .get("agent_config")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|_| config_error("Invalid agent_config"))?
                .unwrap_or_default();
            let user_id = required_string(object, "user_id")?;
            let scope_id = required_scope(object)?;
            let session_id = required_string(object, "session_id")?;
            let history_message_count =
                optional_i64(object, "gen_mem_with_history_msg_num", 10, 0, i64::MAX)?;
            let gen_mem = match object.get("gen_mem") {
                None => true,
                Some(value) => value
                    .as_bool()
                    .ok_or_else(|| config_error("gen_mem must be a boolean"))?,
            };
            let timestamp = object
                .get("timestamp")
                .filter(|value| !value.is_null())
                .map(|value| {
                    // 复用核心请求字段的时间类型，按 RFC 3339 解析并归一到 UTC。
                    serde_json::from_value(value.clone())
                        .map_err(|_| config_error("Invalid timestamp"))
                })
                .transpose()?;
            let result = memory
                .add_messages_full(AddMessagesRequest {
                    messages: &messages,
                    agent_config: &agent_config,
                    user_id: &user_id,
                    scope_id: &scope_id,
                    session_id: &session_id,
                    timestamp,
                    gen_mem,
                    gen_mem_with_history_msg_num: history_message_count,
                })
                .await?;
            serde_json::to_value(result)
                .map_err(|_| config_error("Failed to serialize memory result"))
        }
        _ => Err(config_error("Unsupported memory operation")),
    }
}

fn read_string(env: &mut JNIEnv, value: JString) -> Result<String, BaseError> {
    if value.is_null() {
        return Err(config_error("LongTermMemory arguments must not be null"));
    }
    env.get_string(&value)
        .map(|value| value.into())
        .map_err(|_| config_error("Invalid LongTermMemory string argument"))
}

/// 注册 Java 长期记忆类的原生方法，兼容缺少该类的旧版 SDK。
pub fn register_long_term_memory_methods(env: &mut JNIEnv) {
    let methods = [
        ("create", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", native_create as *mut std::ffi::c_void),
        ("search", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;I)Ljava/lang/String;", native_search as *mut std::ffi::c_void),
        ("destroy", "(Ljava/lang/String;)Ljava/lang/String;", native_destroy as *mut std::ffi::c_void),
    ].map(|(name, sig, fn_ptr)| jni::NativeMethod { name: name.into(), sig: sig.into(), fn_ptr });
    if let Err(error) = env.register_native_methods(CLASS_PATH, &methods) {
        // 旧版 SDK 没有这个类；不要让待处理异常阻断后续 JNI 注册。
        let _ = env.exception_clear();
        log::warn!("LongTermMemory JNI methods unavailable: {error}");
        return;
    }

    // 扩展方法单独注册，避免旧版 Java 类缺少某个扩展方法时阻断原有句柄释放接口。
    let extensions = [
        jni::NativeMethod {
            name: "operate".into(),
            sig: "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: native_operate as *mut std::ffi::c_void,
        },
        // 跨 .so Arc 桥：借用指针 + vector 开关 + 构建指纹的原子快照，
        // 供 core AAR 的 ReActAgentMemoryRail 装配使用。
        jni::NativeMethod {
            name: "engineInfo".into(),
            sig: "(Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: native_engine_info as *mut std::ffi::c_void,
        },
    ];
    if let Err(error) = env.register_native_methods(CLASS_PATH, &extensions) {
        let _ = env.exception_clear();
        log::debug!("LongTermMemory extension methods unavailable in this Java SDK: {error}");
    }
}

extern "system" fn native_create(
    mut env: JNIEnv,
    _class: JClass,
    client: JString,
    request: JString,
    config: JString,
) -> jstring {
    let result = (|| {
        let client = read_string(&mut env, client)?;
        let request = read_string(&mut env, request)?;
        let config = read_string(&mut env, config)?;
        crate::TOKIO_RUNTIME.block_on(create_memory(&client, &request, &config))
    })();
    response(&mut env, result, &[])
}

extern "system" fn native_search(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
    query: JString,
    user: JString,
    scope: JString,
    limit: jint,
) -> jstring {
    let mut secrets = Vec::new();
    let result = (|| {
        let id = read_string(&mut env, id)?;
        let query = read_string(&mut env, query)?;
        let user = read_string(&mut env, user)?;
        let scope = read_string(&mut env, scope)?;
        let memory = get_memory(&id)?;
        secrets = memory.secrets.clone();
        crate::TOKIO_RUNTIME.block_on(search_memory(
            &memory.engine,
            memory.vector_enabled,
            &query,
            &user,
            &scope,
            limit,
        ))
    })();
    response(&mut env, result, &secrets)
}

extern "system" fn native_operate(
    mut env: JNIEnv,
    _class: JClass,
    id: JString,
    operation: JString,
) -> jstring {
    let mut secrets = Vec::new();
    let result = (|| {
        let id = read_string(&mut env, id)?;
        let operation = read_string(&mut env, operation)?;
        let memory = get_memory(&id)?;
        secrets = memory.secrets.clone();
        if let Ok(value) = serde_json::from_str::<Value>(&operation) {
            collect_secrets(&value, &mut secrets);
        }
        crate::TOKIO_RUNTIME.block_on(operate_memory(
            &memory.engine,
            memory.vector_enabled,
            &operation,
        ))
    })();
    response(&mut env, result, &secrets)
}

extern "system" fn native_destroy(mut env: JNIEnv, _class: JClass, id: JString) -> jstring {
    let result = read_string(&mut env, id)
        .and_then(|id| {
            // 先释放在册借用（若跨 .so rail 曾取过指针），再释放 Java 宿主句柄；
            // rail 自持的独立引用不受影响（与 close() 的既有语义一致）。
            release_borrow(&id);
            remove_memory(&id)
        })
        .map(|removed| json!({"status":"ok", "removed":removed}));
    response(&mut env, result, &[])
}

extern "system" fn native_engine_info(mut env: JNIEnv, _class: JClass, id: JString) -> jstring {
    let result = read_string(&mut env, id).and_then(|id| engine_info(&id));
    response(&mut env, result, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_handle_rejects_lookup_without_invalidating_retained_engine() {
        let engine = Arc::new(LongTermMemory::new());
        let weak = Arc::downgrade(&engine);
        let id = register_memory(MemoryHandle {
            engine,
            vector_enabled: false,
            secrets: Vec::new(),
        })
        .unwrap();
        let attached = get_memory(&id).unwrap();
        assert!(remove_memory(&id).unwrap());
        assert!(get_memory(&id).is_err());
        assert!(!remove_memory(&id).unwrap());
        assert!(weak.upgrade().is_some());
        drop(attached);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn unknown_handle_errors_do_not_echo_the_handle() {
        let input = "credential-like-untrusted-handle";
        let error = get_memory(input).err().unwrap();
        assert!(!error.message().contains(input));
    }

    #[tokio::test]
    async fn unsupported_or_malformed_operations_are_rejected() {
        let memory = LongTermMemory::new();
        for request in ["not-json", "[]", "{}", r#"{"operation":"unknown"}"#] {
            assert!(
                operate_memory(&memory, false, request).await.is_err(),
                "{request}"
            );
        }
    }

    #[tokio::test]
    async fn searches_validate_scope_and_numeric_fields_without_an_embedding_service() {
        let memory = LongTermMemory::new();
        for operation in ["search_user_mem", "search_user_history_summary"] {
            let request = json!({
                "operation": operation, "user_id": "user", "scope_id": "scope"
            });
            // 缺省数值继续使用原有默认值，合法的有限阈值不额外限制范围。
            assert_eq!(
                operate_memory(&memory, false, &request.to_string())
                    .await
                    .unwrap(),
                json!([])
            );
            for threshold in [-2.5, 0.0, 3.5] {
                let mut candidate = request.clone();
                candidate["threshold"] = json!(threshold);
                assert!(operate_memory(&memory, false, &candidate.to_string())
                    .await
                    .is_ok());
            }
            for (field, values) in [
                (
                    "num",
                    vec![
                        json!(0),
                        json!(-1),
                        json!(1001),
                        json!(1.5),
                        json!("10"),
                        json!(null),
                        json!(true),
                    ],
                ),
                ("threshold", vec![json!("0.5"), json!(null), json!(false)]),
                (
                    "scope_id",
                    vec![
                        json!("bad/scope"),
                        json!("x".repeat(129)),
                        json!(" "),
                        json!(null),
                    ],
                ),
            ] {
                for value in values {
                    let mut candidate = request.clone();
                    candidate[field] = value;
                    let error = operate_memory(&memory, false, &candidate.to_string())
                        .await
                        .err()
                        .unwrap();
                    assert!(error.message().contains(field), "{}", error.message());
                }
            }
        }
    }

    #[tokio::test]
    async fn pagination_and_recent_message_numbers_are_validated_before_storage_access() {
        let memory = LongTermMemory::new();
        for (operation, field, invalid_values) in [
            (
                "get_user_mem_by_page",
                "page_size",
                vec![json!(0), json!(1001), json!("5"), json!(null), json!(1.5)],
            ),
            (
                "get_user_mem_by_page",
                "page_idx",
                vec![json!(0), json!(-1), json!(false), json!(null), json!(1.5)],
            ),
            (
                "get_recent_messages",
                "num",
                vec![json!(0), json!(1001), json!("5"), json!(null), json!(1.5)],
            ),
        ] {
            for invalid in invalid_values {
                let mut request = json!({
                    "operation": operation, "user_id": "user",
                    "scope_id": "scope", "session_id": "session"
                });
                request[field] = invalid;
                let error = operate_memory(&memory, false, &request.to_string())
                    .await
                    .err()
                    .unwrap();
                assert!(error.message().contains(field), "{}", error.message());
            }
        }
        let overflow = json!({
            "operation": "get_user_mem_by_page", "user_id": "user",
            "scope_id": "scope", "page_size": 1000, "page_idx": i64::MAX
        });
        let error = operate_memory(&memory, false, &overflow.to_string())
            .await
            .err()
            .unwrap();
        assert!(error.message().contains("offset"));
    }

    #[tokio::test]
    async fn adding_messages_rejects_invalid_history_count_and_malformed_message_elements() {
        let memory = LongTermMemory::new();
        let request = json!({
            "operation": "add_messages_full", "user_id": "user",
            "scope_id": "scope", "session_id": "session",
            "messages": [{"role": "user", "content": "hello"}], "gen_mem": false
        });
        for invalid in [json!(-1), json!(1.5), json!("10"), json!(null), json!(true)] {
            let mut candidate = request.clone();
            candidate["gen_mem_with_history_msg_num"] = invalid;
            let error = operate_memory(&memory, false, &candidate.to_string())
                .await
                .err()
                .unwrap();
            assert!(error.message().contains("gen_mem_with_history_msg_num"));
        }
        for messages in [
            json!(null),
            json!([null]),
            json!([{}]),
            json!([{"role": 5}]),
            json!([{"role": "assistant", "tool_calls": [5]}]),
        ] {
            let mut candidate = request.clone();
            candidate["messages"] = messages;
            let error = operate_memory(&memory, false, &candidate.to_string())
                .await
                .err()
                .unwrap();
            assert!(error.message().contains("messages"));
        }
        for count in [0, 10] {
            let mut candidate = request.clone();
            candidate["gen_mem_with_history_msg_num"] = json!(count);
            let error = operate_memory(&memory, false, &candidate.to_string())
                .await
                .err()
                .unwrap();
            assert!(!error.message().contains("gen_mem_with_history_msg_num"));
        }
    }

    #[test]
    fn scope_config_redaction_removes_provider_keys() {
        let value = json!({
            "model_cfg": {"model_name": "x", "api_key": "secret-a"},
            "model_client_cfg": {"api_key": "secret-b", "headers": {"Authorization": "secret-d"}},
            "embedding_cfg": {"api_key": "secret-c"}
        });
        let redacted = redact_scope_config(value);
        let rendered = redacted.to_string();
        assert!(!rendered.contains("secret-a"));
        assert!(!rendered.contains("secret-b"));
        assert!(!rendered.contains("secret-c"));
        assert!(!rendered.contains("secret-d"));
    }

    /// 测试期注册的 Custom 模型 handler（与宿主 `JniModelProvider.register`
    /// 同机制）：gen_mem=false 的用例不会真正调用它，submit 一旦被调即失败
    /// （暴露测试假设失效）。
    struct NoopModelHandler;

    impl openjiuwen_core::models::CustomModelHandler for NoopModelHandler {
        fn submit(
            &self,
            _request: openjiuwen_core::models::CustomModelRequest,
            _sink: openjiuwen_core::models::CustomModelEventSink,
        ) -> Result<(), BaseError> {
            panic!("NoopModelHandler must not be invoked");
        }

        fn cancel(
            &self,
            _call_id: &str,
        ) -> Result<openjiuwen_core::models::CancelOutcome, BaseError> {
            Ok(openjiuwen_core::models::CancelOutcome::Unsupported)
        }
    }

    #[tokio::test]
    async fn in_memory_operations_store_messages_and_validate_timestamps_before_writing() {
        // 两刀面无 models-openai：抽取模型只能经 Custom（构造期按 client_id
        // 解析注册表，与宿主 JniModelProvider.register 同机制）。
        // 注册表全局且重复 id 被拒，用例 id 唯一、尾部注销防串扰。
        let client_id = "memory-in-memory-test";
        openjiuwen_core::models::register_custom_model(
            client_id,
            std::sync::Arc::new(NoopModelHandler),
        )
        .expect("register custom model");
        let created = create_memory(
            r#"{"client_id":"memory-in-memory-test","client_provider":"custom","api_key":"unused","api_base":"unused"}"#,
            r#"{"model_name":"test-model"}"#,
            r#"{"backend":"in_memory"}"#,
        )
        .await
        .unwrap();
        let id = created["memory_id"].as_str().unwrap();
        let handle = get_memory(id).unwrap();
        // 先移除句柄，验证调用方持有的 Arc 不依赖注册表锁或句柄寿命。
        remove_memory(id).unwrap();
        let mut request = json!({
            "operation": "add_messages_full", "user_id": "user", "scope_id": "scope",
            "session_id": "session", "messages": [{"role": "user", "content": "stored"}],
            "timestamp": "2026-10-31T08:00:00+08:00", "gen_mem": false,
            "gen_mem_with_history_msg_num": 0
        });
        operate_memory(&handle.engine, false, &request.to_string())
            .await
            .unwrap();
        for invalid in [json!("invalid"), json!(123), json!({})] {
            request["timestamp"] = invalid;
            let error = operate_memory(&handle.engine, false, &request.to_string())
                .await
                .err()
                .unwrap();
            assert!(error.message().contains("timestamp"));
        }
        let recent = operate_memory(
            &handle.engine,
            false,
            &json!({
                "operation": "get_recent_messages", "user_id": "user", "scope_id": "scope",
                "session_id": "session", "num": 10
            })
            .to_string(),
        )
        .await
        .unwrap();
        assert_eq!(recent.as_array().unwrap().len(), 1);
        assert_eq!(recent[0]["content"], "stored");
        assert!(openjiuwen_core::models::unregister_custom_model(client_id));
    }

    #[tokio::test]
    async fn create_memory_assembles_the_fast_path_dictionary() {
        // 词典经「摘出子树 → from_value 单次解析」装配：引擎构造成功即
        // 证明整链可用（kv_write_fast_path=true 而词典缺失会在装配期报错）。
        let client_id = "memory-fastpath-dict-test";
        openjiuwen_core::models::register_custom_model(
            client_id,
            std::sync::Arc::new(NoopModelHandler),
        )
        .expect("register custom model");
        let created = create_memory(
            r#"{"client_id":"memory-fastpath-dict-test","client_provider":"custom","api_key":"unused","api_base":"unused"}"#,
            r#"{"model_name":"test-model"}"#,
            r#"{"backend":"in_memory","fast_path":{"directive_gated":true,"kv_write_fast_path":true,
                "dictionary":{"version":1,"dictionary":[{"key":"氛围灯颜色","type":"enum","values":["红","蓝"]}]}}}"#,
        )
        .await
        .unwrap();
        let id = created["memory_id"].as_str().unwrap();
        assert!(get_memory(id).is_ok());
        remove_memory(id).unwrap();
        assert!(openjiuwen_core::models::unregister_custom_model(client_id));
    }

    #[tokio::test]
    async fn create_memory_rejects_an_invalid_dictionary() {
        let client_id = "memory-fastpath-invalid-test";
        openjiuwen_core::models::register_custom_model(
            client_id,
            std::sync::Arc::new(NoopModelHandler),
        )
        .expect("register custom model");
        let error = create_memory(
            r#"{"client_id":"memory-fastpath-invalid-test","client_provider":"custom","api_key":"unused","api_base":"unused"}"#,
            r#"{"model_name":"test-model"}"#,
            r#"{"backend":"in_memory","fast_path":{"kv_write_fast_path":true,
                "dictionary":{"dictionary":[]}}}"#,
        )
        .await
        .err()
        .unwrap();
        assert_eq!(error.code(), 158001);
        assert!(openjiuwen_core::models::unregister_custom_model(client_id));
    }

    #[tokio::test]
    async fn invalid_model_configuration_does_not_expose_credentials() {
        let secret = "memory-test-secret";
        let error = create_memory(
            r#"{"client_id":"test","client_provider":"unknown-provider-memory-test-secret","api_key":"memory-test-secret","api_base":"https://invalid.local/v1"}"#,
            r#"{"model_name":"memory-test"}"#,
            "{}",
        ).await.err().unwrap();
        assert!(!error.message().contains(secret));
        assert!(error.message().contains("[REDACTED]"));
    }

    #[test]
    fn build_id_is_injected_and_well_formed() {
        // 指纹 = <版本>-<os>-<arch>-<hash16>；末段必须是 16 位 hex。
        let parts: Vec<&str> = env!("OPENJIUWEN_CORE_BUILD_ID").split('-').collect();
        assert!(parts.len() >= 4, "OPENJIUWEN_CORE_BUILD_ID={}", parts.len());
        let digest = parts[parts.len() - 1];
        assert_eq!(digest.len(), 16);
        assert!(digest.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn engine_borrow_is_idempotent_and_destroy_releases_it() {
        let engine = Arc::new(LongTermMemory::new());
        let weak = Arc::downgrade(&engine);
        let id = register_memory(MemoryHandle {
            engine,
            vector_enabled: false,
            secrets: Vec::new(),
        })
        .unwrap();
        let (first, _) = borrow_engine_ptr(&id).unwrap();
        let (second, _) = borrow_engine_ptr(&id).unwrap();
        assert_eq!(first, second, "同一 id 重复借用必须返回同一指针（幂等）");

        // 模拟 core AAR 侧 attach：from_raw → clone 给 rail → into_raw 原样归还。
        let rail = unsafe {
            let recovered = Arc::from_raw(first as *const LongTermMemory);
            let rail = recovered.clone();
            let returned = Arc::into_raw(recovered) as usize;
            assert_eq!(returned, first, "归还的必须是与借用相同的指针值");
            rail
        };

        // destroy：释放在册借用 + 移除句柄；rail 独立引用仍保活引擎。
        release_borrow(&id);
        remove_memory(&id).unwrap();
        assert!(weak.upgrade().is_some(), "rail 引用必须保活引擎");
        drop(rail);
        assert!(weak.upgrade().is_none(), "最后一份引用释放后引擎才可回收");

        // destroy 后再借用必须报错，而不是复活已销毁句柄。
        assert!(borrow_engine_ptr(&id).is_err());
    }

    #[test]
    fn engine_info_snapshot_carries_bridge_metadata() {
        let engine = Arc::new(LongTermMemory::new());
        let id = register_memory(MemoryHandle {
            engine,
            vector_enabled: true,
            secrets: Vec::new(),
        })
        .unwrap();
        let info = engine_info(&id).unwrap();
        // 指针为非零十进制字符串（防中间层按 double 解析的精度歧义）。
        let ptr = info["engine_ptr"].as_str().unwrap();
        assert!(usize::from_str_radix(ptr, 10).is_ok_and(|p| p != 0));
        assert_eq!(info["vector_enabled"], json!(true));
        assert_eq!(info["build_id"], json!(env!("OPENJIUWEN_CORE_BUILD_ID")));
        assert_eq!(info["core_version"], json!(env!("CARGO_PKG_VERSION")));
        // 与 borrow_engine_ptr 幂等一致：两次快照携带同一指针。
        let (ptr_direct, _) = borrow_engine_ptr(&id).unwrap();
        assert_eq!(ptr, ptr_direct.to_string());
        release_borrow(&id);
        remove_memory(&id).unwrap();
    }

    #[test]
    fn release_borrow_without_a_borrow_is_a_no_op() {
        let engine = Arc::new(LongTermMemory::new());
        let weak = Arc::downgrade(&engine);
        let id = register_memory(MemoryHandle {
            engine,
            vector_enabled: false,
            secrets: Vec::new(),
        })
        .unwrap();
        // 从未借用过：释放必须是幂等 no-op，不影响句柄存活。
        release_borrow(&id);
        assert!(get_memory(&id).is_ok());
        remove_memory(&id).unwrap();
        assert!(weak.upgrade().is_none());
    }
}
