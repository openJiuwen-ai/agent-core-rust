//! 端侧与 AgentCommonSDK 共用会话入口，协议端口仅在 L2 和 Full 开放。异步操作在共享运行时执行，JVM 调用线程不等待网络和宿主回调。

#[cfg(any(feature = "l2", feature = "full"))]
mod a2a;
mod callbacks;
#[cfg(any(feature = "l2", feature = "full"))]
mod mcp;
#[cfg(any(feature = "l2", feature = "full"))]
mod ports;
#[cfg(any(feature = "l2", feature = "full"))]
mod wire;

mod jvm;
mod local;
use jvm::{java, JavaRef};
use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::{
    atomic::{AtomicI64, Ordering},
    Arc, LazyLock, Mutex, MutexGuard,
};

use futures::FutureExt;
use jni::objects::{GlobalRef, JClass, JObject, JString};
use jni::sys::{jboolean, jlong, jstring};
use jni::{JNIEnv, NativeMethod};
#[cfg(any(feature = "l2", feature = "full"))]
use openjiuwen_core::duplexagent::protocol::A2aIngressAdapter;
use openjiuwen_core::duplexagent::session::*;
use openjiuwen_core::duplexagent::DuplexReActAgent;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};

use crate::helpers::{extract_jstring, find_class, new_jstring};
use crate::TOKIO_RUNTIME;
#[cfg(any(feature = "l2", feature = "full"))]
use callbacks::deliver;
use callbacks::Host;

type BridgeResult<T> = Result<T, String>;
type Resource = Arc<dyn Any + Send + Sync>;
static NEXT: AtomicI64 = AtomicI64::new(1);
static RESOURCES: LazyLock<Mutex<HashMap<i64, Resource>>> = LazyLock::new(Mutex::default);

fn lock<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn store<T: Any + Send + Sync>(value: T) -> i64 {
    store_resource(Arc::new(value))
}

fn store_resource(value: Resource) -> i64 {
    let key = NEXT.fetch_add(1, Ordering::Relaxed);
    lock(&RESOURCES).insert(key, value);
    key
}

fn get<T: Any + Send + Sync>(key: i64) -> BridgeResult<Arc<T>> {
    typed(lock(&RESOURCES).get(&key).cloned())
}

fn typed<T: Any + Send + Sync>(resource: Option<Resource>) -> BridgeResult<Arc<T>> {
    resource
        .and_then(|value| value.downcast().ok())
        .ok_or_else(|| "closed or invalid native handle".into())
}

fn remove(key: i64) {
    // 析构全局引用时不可持有表锁，Java 回调可能重入。
    let entry = lock(&RESOURCES).remove(&key);
    drop(entry);
}

fn decode<T: DeserializeOwned>(value: Value) -> BridgeResult<T> {
    serde_json::from_value(value).map_err(|e| e.to_string())
}

fn field<T: DeserializeOwned>(value: &Value, name: &str) -> BridgeResult<T> {
    T::deserialize(&value[name]).map_err(|e| format!("{name}: {e}"))
}

fn encode(value: impl Serialize) -> BridgeResult<Value> {
    serde_json::to_value(value).map_err(|e| e.to_string())
}

fn params(env: &mut JNIEnv, data: JString) -> BridgeResult<Value> {
    serde_json::from_str(&extract_jstring(env, data)).map_err(|e| e.to_string())
}

fn retain(env: &mut JNIEnv, object: JObject) -> BridgeResult<Arc<JavaRef>> {
    if object.is_null() {
        return Err("null Java callback".into());
    }
    env.new_global_ref(object)
        .map(|value| Arc::new(JavaRef { inner: value }))
        .map_err(|e| e.to_string())
}

fn guarded<T: Default>(env: &mut JNIEnv, call: impl FnOnce(&mut JNIEnv) -> BridgeResult<T>) -> T {
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
        let _runtime = TOKIO_RUNTIME.enter();
        call(env)
    }))
    .unwrap_or_else(|_| Err("native session operation panicked".into()));
    match result {
        Ok(value) => value,
        Err(message) => {
            if !env.exception_check().unwrap_or(true) {
                let _ = env.throw_new("java/lang/IllegalArgumentException", message);
            }
            T::default()
        }
    }
}

#[cfg(any(feature = "l2", feature = "full"))]
struct Attempt {
    cancel: Arc<dyn Fn(String) + Send + Sync>,
    handle: Mutex<Option<Handle>>,
}

#[cfg(any(feature = "l2", feature = "full"))]
fn attempt(task: Handle) -> i64 {
    store(Attempt {
        cancel: task.canceller(),
        handle: Mutex::new(Some(task)),
    })
}

#[cfg(any(feature = "l2", feature = "full"))]
fn bound(host: Host) -> BoundCall {
    BoundCall::new(move |report| {
        host.now("report", json!({"report":report}))
            .unwrap_or_else(|e| Receipt::new(report.delivery_id, "CLOSED", e.to_string(), 0))
    })
}

#[cfg(any(feature = "l2", feature = "full"))]
extern "system" fn allocate(
    mut env: JNIEnv,
    _: JClass,
    kind: JString,
    port: JObject,
    data: JString,
) -> jlong {
    guarded(&mut env, |env| {
        let kind = extract_jstring(env, kind);
        let args = params(env, data)?;
        let host = Host::optional(env, port)?;
        match kind.as_str() {
            "agent" => ports::start(Host::required(host)?, args).map(|agent| store_resource(agent)),
            "ingress" => Ok(store(A2aIngressAdapter::default())),
            "reports" => callbacks::bind_reports(decode(args)?),
            "a2a" => a2a::create(args, Host::required(host)?),
            "a2aAttempt" => a2a::start(Host::required(host)?, args).map(attempt),
            "remoteStream" => a2a::stream(Host::required(host)?, args).map(attempt),
            "mcpAttempt" => mcp::start(Host::required(host)?, args).map(attempt),
            "rpcHandler" => a2a::handler(decode(args)?),
            "publisher" => a2a::publisher(decode(args)?, Host::required(host)?),
            _ => wire::create(&kind, host, args),
        }
    })
}

extern "system" fn dispose(_: JNIEnv, _: JClass, key: jlong) {
    remove(key);
}

fn sync(key: i64, op: &str, args: Value) -> BridgeResult<Value> {
    if op == "unbind" {
        if let Ok(opened) = get::<Opened>(key) {
            if let Some(local) = &opened.local {
                local.unbind(&decode::<String>(args)?);
            }
        }
        return Ok(Value::Null);
    }
    #[cfg(any(feature = "l2", feature = "full"))]
    return hosted_sync(key, op, args);
    #[cfg(not(any(feature = "l2", feature = "full")))]
    Err("unsupported device operation".into())
}

#[cfg(any(feature = "l2", feature = "full"))]
fn hosted_sync(key: i64, op: &str, args: Value) -> BridgeResult<Value> {
    match op {
        "reload" => encode(get::<DuplexReActAgent>(key)?.reload_definition(decode(args)?)),
        "report" => encode(get::<BoundCall>(key)?.report(decode(args)?)),
        "frame" | "fail" | "rpcSent" | "rpcResult" | "httpData" | "httpError" | "httpComplete" => {
            callbacks::event(key, op, args)
        }
        "append" => {
            let snapshot: Snapshot = field(&args, "snapshot")?;
            let mut write = field(&args, "write")?;
            let updated = snapshot
                .append(&mut write, field(&args, "edits")?)
                .map_err(|e| e.to_string())?;
            Ok(json!({"snapshot": updated, "write": write}))
        }
        "cancelAttempt" => {
            if let Ok(attempt) = get::<Attempt>(key) {
                (attempt.cancel)(decode(args)?);
            }
            Ok(Value::Null)
        }
        "rpc" | "instances" | "releaseScope" | "clearTasks" | "announce" | "publish"
        | "terminal" | "completed" | "failure" | "submissionFailed" => a2a::sync(key, op, args),
        "prepare" | "mcpResult" | "deduplication" | "usesTasks" | "taskTtl" => mcp::sync(op, args),
        "expression" => {
            use openjiuwen_core::common::exception::StatusCode;
            use openjiuwen_core::workflow::ExpressionCondition;
            let expression: String = field(&args, "expression")?;
            let variables = field(&args, "variables")?;
            let result = ExpressionCondition::new(expression)
                .and_then(|condition| condition.evaluate_variables(&variables));
            Ok(match result {
                Ok(value) => json!({"value":value}),
                Err(error) => {
                    json!({"syntax":error.status()==StatusCode::ExpressionSyntaxError,"error":error.to_string()})
                }
            })
        }
        _ => wire::sync(op, args),
    }
}

extern "system" fn invoke(
    mut env: JNIEnv,
    _: JClass,
    key: jlong,
    op: JString,
    data: JString,
) -> jstring {
    guarded(&mut env, |env| {
        let op = extract_jstring(env, op);
        let value = sync(key, &op, params(env, data)?)?;
        Ok(new_jstring(env, &value.to_string()))
    })
}

struct Opened {
    session: Session,
    local: Option<local::Bindings>,
}

async fn operation(
    resource: Option<Resource>,
    op: String,
    args: Value,
    #[cfg(any(feature = "l2", feature = "full"))] host: Option<Host>,
) -> BridgeResult<Value> {
    match op.as_str() {
        "open" => {
            let scope: Scope = field(&args, "scope")?;
            let (agent, local) = if let Some(handle) = args["local"].as_str() {
                let agent = crate::duplex_react_agent::get_duplex_react_agent(handle)
                    .ok_or("duplex agent is closed")?;
                let bindings = local::Bindings::new(agent.clone(), scope.session_id.clone());
                (agent, Some(bindings))
            } else {
                (typed::<DuplexReActAgent>(resource)?, None)
            };
            let session = agent
                .open_session(scope, field(&args, "context")?)
                .await
                .map_err(|e| e.to_string())?;
            let generation = session.generation();
            Ok(json!({"id":store(Opened {session,local}),"generation":generation}))
        }
        "cancel" => encode(
            typed::<Opened>(resource)?
                .session
                .cancel(field(&args, "target")?, field::<String>(&args, "reason")?)
                .await,
        ),
        "release" => encode(
            typed::<Opened>(resource)?
                .session
                .release(&decode::<String>(args)?)
                .await,
        ),
        "released" => encode(typed::<Opened>(resource)?.session.released().await),
        #[cfg(any(feature = "l2", feature = "full"))]
        _ => hosted_operation(resource, op, args, host).await,
        #[cfg(not(any(feature = "l2", feature = "full")))]
        _ => Err("unsupported device operation".into()),
    }
}

#[cfg(any(feature = "l2", feature = "full"))]
async fn hosted_operation(
    resource: Option<Resource>,
    op: String,
    args: Value,
    host: Option<Host>,
) -> BridgeResult<Value> {
    match op.as_str() {
        "refresh" => {
            let agent = typed::<DuplexReActAgent>(resource)?;
            let tenant: String = field(&args, "tenant")?;
            let source: String = field(&args, "source")?;
            encode(agent.refresh_capabilities(&tenant, &source).await)
        }
        "stop" => encode(
            typed::<DuplexReActAgent>(resource)?
                .stop_sessions(&decode::<String>(args)?)
                .await,
        ),
        "exchange" => wire::exchange(typed(resource)?, args, Host::required(host)?).await,
        "releaseIdle" => {
            let release = Host::required(host)?;
            let group = decode::<String>(args)?;
            openjiuwen_core::duplexagent::protocol::A2aHttp::release_when_idle(move |key| {
                release.now("release", json!({"group":key})).unwrap_or(true)
            })(&group);
            Ok(Value::Null)
        }
        "remoteInvoke" => a2a::invoke(typed(resource)?, Host::required(host)?, args).await,
        "ingressCancel" | "ingressReply" => a2a::ingress(typed(resource)?, &op, args).await,
        "probe" | "list" | "discover" => mcp::catalog(typed(resource)?, &op, args).await,
        "attemptStopped" => {
            let attempt = typed::<Attempt>(resource)?;
            let handle = lock(&attempt.handle)
                .take()
                .ok_or("already waiting for stop")?;
            encode(handle.stopped().await)
        }
        _ => Err(format!("unknown native operation {op}")),
    }
}

fn complete(out: Arc<JavaRef>, work: impl Future<Output = BridgeResult<Value>> + Send + 'static) {
    TOKIO_RUNTIME.spawn(async move {
        let result = AssertUnwindSafe(work)
            .catch_unwind()
            .await
            .unwrap_or_else(|_| Err("native session operation panicked".into()));
        // 完成 CompletableFuture 可能同步执行 SDK 回调，不能占用调度线程。
        tokio::task::spawn_blocking(move || jvm::finish_on_worker(out, result));
    });
}

extern "system" fn run(
    mut env: JNIEnv,
    _: JClass,
    key: jlong,
    op: JString,
    data: JString,
    _port: JObject,
    out: JObject,
) {
    guarded(&mut env, |env| {
        let op = extract_jstring(env, op);
        let args = params(env, data)?;
        #[cfg(any(feature = "l2", feature = "full"))]
        let host = Host::optional(env, _port)?;
        // 任务入队前固定资源。会话释放或 Java Cleaner 随后移除表项时，已接收的调用仍能完成。
        let resource = lock(&RESOURCES).get(&key).cloned();
        let out = retain(env, out)?;
        #[cfg(any(feature = "l2", feature = "full"))]
        if op == "parse" {
            // 消息和快照在首次轮询时即可返回。只有取消请求会等待交付或邮箱回执，
            // 这时保留同一个 Future，交给运行时继续执行，不能重复提交取消。
            let mut parsing = Box::pin(a2a::parse(typed(resource)?, args));
            if let Some(response) = parsing.as_mut().now_or_never() {
                jvm::finish(out, response);
            } else {
                complete(out, parsing);
            }
            return Ok(());
        }
        complete(
            out,
            operation(
                resource,
                op,
                args,
                #[cfg(any(feature = "l2", feature = "full"))]
                host,
            ),
        );
        Ok(())
    })
}

extern "system" fn submit(
    mut env: JNIEnv,
    _: JClass,
    key: jlong,
    input: JString,
    ingress: jlong,
    _link: JString,
    _receiver: JObject,
    admitted: JObject,
    completed: JObject,
) {
    guarded(&mut env, |env| {
        let opened = get::<Opened>(key)?;
        let session = &opened.session;
        let input = decode(params(env, input)?)?;
        let admitted = retain(env, admitted)?;
        let completed = retain(env, completed)?;
        let request = if let Some(local) = &opened.local {
            if ingress != 0 {
                return Err("unexpected ingress for local session".into());
            }
            local.submit(input)?
        } else if ingress == 0 {
            session.submit(input)
        } else {
            #[cfg(not(any(feature = "l2", feature = "full")))]
            return Err("ingress unavailable".into());
            #[cfg(any(feature = "l2", feature = "full"))]
            {
                let port = get::<A2aIngressAdapter>(ingress)?;
                let link = extract_jstring(env, _link);
                let sink = retain(env, _receiver)?;
                port.submit_with_ack(session, input, link, move |reply| {
                    let value = serde_json::to_string(&reply)
                        .map_err(|e| PortError::invalid(e.to_string()))?;
                    deliver(&sink, &value).map_err(|reason| PortError::Failure {
                        reason,
                        retryable: true,
                    })
                })
                .map_err(|e| e.to_string())?
            }
        };
        let first = request.clone();
        complete(admitted, async move { encode(first.admitted().await) });
        complete(completed, async move { encode(request.completed().await) });
        Ok(())
    });
}

// Java 取消判定时丢弃独立票据。停止等待会撤销排队或执行中的模型请求。
extern "system" fn evaluate(
    mut env: JNIEnv,
    _: JClass,
    key: jlong,
    data: JString,
    out: JObject,
) -> jlong {
    guarded(&mut env, |env| {
        let opened = get::<Opened>(key)?;
        let input: Input = decode(params(env, data)?)?;
        let result = retain(env, out)?;
        let (tx, mut cancelled) = tokio::sync::oneshot::channel::<()>();
        let ticket = store(tx);
        complete(result, async move {
            let work = async {
                match &opened.local {
                    Some(local) => local.evaluate(input).await,
                    None => encode(
                        opened
                            .session
                            .evaluate(input)
                            .await
                            .map_err(|e| e.to_string())?,
                    ),
                }
            };
            let value = tokio::select! {
                biased;
                _ = &mut cancelled => Err("evaluation cancelled".into()),
                value = work => value,
            };
            remove(ticket);
            value
        });
        Ok(ticket)
    })
}

pub(super) fn register(env: &mut JNIEnv) {
    if let Err(error) = register_methods(env) {
        let _ = env.exception_clear();
        log::error!("注册会话 JNI 接口失败: {error}");
    }
}

fn register_methods(env: &mut JNIEnv) -> jni::errors::Result<()> {
    let class = find_class(env, "com/openjiuwen/jni/JniSession")?;
    jvm::initialize(env, &class)?;
    let methods = [
        NativeMethod {
            name: "historyStore".into(),
            sig: concat!("(Ljava/lang/String;Lcom/openjiuwen/core/session/checkpointer/Checkpointer;",
                "Ljava/util/function/BiFunction;)V").into(),
            fn_ptr: local::history_store as *mut _,
        },
        NativeMethod {
            name: "bindNative".into(),
            sig: concat!("(JLjava/lang/String;Ljava/lang/String;[BLjava/lang/String;",
                "Ljava/util/function/Function;Lcom/openjiuwen/jni/JniSession$Port;)Ljava/lang/String;").into(),
            fn_ptr: local::bind as *mut _,
        },
        NativeMethod {
            name: "evaluateNative".into(),
            sig: "(JLjava/lang/String;Ljava/util/concurrent/CompletableFuture;)J".into(),
            fn_ptr: evaluate as *mut _,
        },
        #[cfg(any(feature = "l2", feature = "full"))]
        NativeMethod {
            name: "allocate".into(),
            sig: "(Ljava/lang/String;Lcom/openjiuwen/jni/JniSession$Port;Ljava/lang/String;)J".into(),
            fn_ptr: allocate as *mut _,
        },
        NativeMethod { name: "dispose".into(), sig: "(J)V".into(), fn_ptr: dispose as *mut _ },
        NativeMethod {
            name: "invoke".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;)Ljava/lang/String;".into(),
            fn_ptr: invoke as *mut _,
        },
        NativeMethod {
            name: "run".into(),
            sig: "(JLjava/lang/String;Ljava/lang/String;Lcom/openjiuwen/jni/JniSession$Port;Ljava/util/concurrent/CompletableFuture;)V".into(),
            fn_ptr: run as *mut _,
        },
        NativeMethod {
            name: "submitNative".into(),
            sig: "(JLjava/lang/String;JLjava/lang/String;Ljava/util/function/Consumer;Ljava/util/concurrent/CompletableFuture;Ljava/util/concurrent/CompletableFuture;)V".into(),
            fn_ptr: submit as *mut _,
        },
        NativeMethod {
            name: "respond".into(), sig: "(JZLjava/lang/String;)V".into(),
            fn_ptr: callbacks::respond as *mut _,
        },
        #[cfg(any(feature = "l2", feature = "full"))]
        NativeMethod {
            name: "live".into(), sig: "(J)Z".into(), fn_ptr: callbacks::live as *mut _,
        },
        NativeMethod {
            name: "onCancel".into(), sig: "(JLjava/util/function/Consumer;)V".into(),
            fn_ptr: callbacks::on_cancel as *mut _,
        },
    ];
    env.register_native_methods(class, &methods)
}
