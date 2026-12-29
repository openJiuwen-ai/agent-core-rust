//! AgentCommonSDK 会话和协议的 JNI 入口。异步操作在共享运行时执行，JVM 调用线程不等待网络和宿主回调。

mod a2a;
mod callbacks;
mod mcp;
mod ports;
mod wire;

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
use openjiuwen_core::duplexagent::protocol::A2aIngressAdapter;
use openjiuwen_core::duplexagent::session::*;
use openjiuwen_core::duplexagent::DuplexReActAgent;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};

use crate::helpers::{extract_jstring, find_class, new_jstring};
use crate::TOKIO_RUNTIME;
use callbacks::{deliver, Host};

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

fn retain(env: &mut JNIEnv, object: JObject) -> BridgeResult<Arc<callbacks::JavaRef>> {
    if object.is_null() {
        return Err("null Java callback".into());
    }
    env.new_global_ref(object)
        .map(|value| Arc::new(callbacks::JavaRef { inner: value }))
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

struct Attempt {
    cancel: Arc<dyn Fn(String) + Send + Sync>,
    handle: Mutex<Option<Handle>>,
}

fn attempt(task: Handle) -> i64 {
    store(Attempt {
        cancel: task.canceller(),
        handle: Mutex::new(Some(task)),
    })
}

fn bound(host: Host) -> BoundCall {
    BoundCall::new(move |report| {
        host.now("report", json!({"report":report}))
            .unwrap_or_else(|e| Receipt::new(report.delivery_id, "CLOSED", e.to_string(), 0))
    })
}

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

async fn operation(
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
        "open" => {
            let agent = typed::<DuplexReActAgent>(resource)?;
            let session = agent
                .open_session(field(&args, "scope")?, field(&args, "context")?)
                .await
                .map_err(|e| e.to_string())?;
            let generation = session.generation();
            Ok(json!({"id":store(session),"generation":generation}))
        }
        "stop" => encode(
            typed::<DuplexReActAgent>(resource)?
                .stop_sessions(&decode::<String>(args)?)
                .await,
        ),
        "cancel" => encode(
            typed::<Session>(resource)?
                .cancel(field(&args, "target")?, field::<String>(&args, "reason")?)
                .await,
        ),
        "release" => encode(
            typed::<Session>(resource)?
                .release(&decode::<String>(args)?)
                .await,
        ),
        "released" => encode(typed::<Session>(resource)?.released().await),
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

fn complete(
    out: Arc<callbacks::JavaRef>,
    work: impl Future<Output = BridgeResult<Value>> + Send + 'static,
) {
    TOKIO_RUNTIME.spawn(async move {
        let result = AssertUnwindSafe(work)
            .catch_unwind()
            .await
            .unwrap_or_else(|_| Err("native session operation panicked".into()));
        // 完成 CompletableFuture 可能同步执行 SDK 回调，不能占用调度线程。
        tokio::task::spawn_blocking(move || callbacks::finish(out, result));
    });
}

extern "system" fn run(
    mut env: JNIEnv,
    _: JClass,
    key: jlong,
    op: JString,
    data: JString,
    port: JObject,
    out: JObject,
) {
    guarded(&mut env, |env| {
        let op = extract_jstring(env, op);
        let args = params(env, data)?;
        let host = Host::optional(env, port)?;
        // 任务入队前固定资源。会话释放或 Java Cleaner 随后移除表项时，已接收的调用仍能完成。
        let resource = lock(&RESOURCES).get(&key).cloned();
        let out = retain(env, out)?;
        if op == "parse" {
            // 消息和快照在首次轮询时即可返回。只有取消请求会等待交付或邮箱回执，
            // 这时保留同一个 Future，交给运行时继续执行，不能重复提交取消。
            let mut parsing = Box::pin(a2a::parse(typed(resource)?, args));
            if let Some(response) = parsing.as_mut().now_or_never() {
                callbacks::finish(out, response);
            } else {
                complete(out, parsing);
            }
        } else {
            complete(out, operation(resource, op, args, host));
        }
        Ok(())
    })
}

extern "system" fn submit(
    mut env: JNIEnv,
    _: JClass,
    key: jlong,
    input: JString,
    ingress: jlong,
    link: JString,
    receiver: JObject,
    admitted: JObject,
    completed: JObject,
) {
    guarded(&mut env, |env| {
        let session = get::<Session>(key)?;
        let input = decode(params(env, input)?)?;
        let admitted = retain(env, admitted)?;
        let completed = retain(env, completed)?;
        let request = if ingress == 0 {
            session.submit(input)
        } else {
            let port = get::<A2aIngressAdapter>(ingress)?;
            let link = extract_jstring(env, link);
            let sink = retain(env, receiver)?;
            port.submit_with_ack(&session, input, link, move |reply| {
                let value =
                    serde_json::to_string(&reply).map_err(|e| PortError::invalid(e.to_string()))?;
                deliver(&sink, &value).map_err(|reason| PortError::Failure {
                    reason,
                    retryable: true,
                })
            })
            .map_err(|e| e.to_string())?
        };
        let first = request.clone();
        complete(admitted, async move { encode(first.admitted().await) });
        complete(completed, async move { encode(request.completed().await) });
        Ok(())
    });
}

pub(super) fn register(env: &mut JNIEnv) {
    if let Err(error) = register_methods(env) {
        let _ = env.exception_clear();
        log::error!("注册会话 JNI 接口失败: {error}");
    }
}

fn register_methods(env: &mut JNIEnv) -> jni::errors::Result<()> {
    let class = find_class(env, "com/openjiuwen/jni/JniSession")?;
    callbacks::initialize(env, &class)?;
    let methods = [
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
