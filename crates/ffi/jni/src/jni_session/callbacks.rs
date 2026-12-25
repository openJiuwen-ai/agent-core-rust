//! 跨线程回调只保存 GlobalRef。票据跟随等待方的 future，超时、取消和正常完成都回收。

use super::*;
use jni::objects::JValue;
use std::sync::OnceLock;
use tokio::sync::oneshot;

static JAVA: OnceLock<(jni::JavaVM, GlobalRef)> = OnceLock::new();

pub(super) struct JavaRef {
    pub(super) inner: GlobalRef,
}

impl Drop for JavaRef {
    fn drop(&mut self) {
        // 最后一个引用可能由仅负责计时的 Tokio 线程释放。先附着该线程，
        // 避免每销毁一个回调都由 jni 临时附着再分离。
        if let Some((vm, _)) = JAVA.get() {
            let _ = vm.attach_current_thread_as_daemon();
        }
    }
}

pub(super) fn initialize(env: &mut JNIEnv, class: &JClass) -> jni::errors::Result<()> {
    let _ = JAVA.set((env.get_java_vm()?, env.new_global_ref(class)?));
    Ok(())
}

fn java<T>(call: impl FnOnce(&mut JNIEnv, &JClass) -> jni::errors::Result<T>) -> BridgeResult<T> {
    let (vm, class) = JAVA.get().ok_or("missing session JVM")?;
    let mut env = vm
        .attach_current_thread_as_daemon()
        .map_err(|e| e.to_string())?;
    let class: &JClass = class.as_obj().into();
    env.with_local_frame(24, |env| call(env, class))
        .map_err(|error| {
            let _ = env.exception_clear();
            format!("session callback: {error}")
        })
}

pub(super) fn deliver(target: &JavaRef, value: &str) -> BridgeResult<()> {
    java(|env, _| {
        let body = JObject::from(env.new_string(value)?);
        env.call_method(
            target.inner.as_obj(),
            "accept",
            "(Ljava/lang/Object;)V",
            &[JValue::Object(&body)],
        )?;
        Ok(())
    })
}

fn consume(target: &JavaRef, value: &str) {
    if let Err(error) = deliver(target, value) {
        log::warn!("Java 取消回调异常: {error}");
    }
}

pub(super) fn finish(out: Arc<JavaRef>, result: BridgeResult<Value>) {
    let success = result.is_ok();
    let text = match result {
        Ok(value) => value.to_string(),
        Err(reason) => reason,
    };
    let result = java(|env, class| {
        let body = JObject::from(env.new_string(text)?);
        env.call_static_method(
            class,
            "finish",
            "(Ljava/util/concurrent/CompletableFuture;ZLjava/lang/String;)V",
            &[
                JValue::Object(out.inner.as_obj()),
                JValue::Bool(success.into()),
                JValue::Object(&body),
            ],
        )?;
        Ok(())
    });
    if let Err(error) = result {
        log::warn!("Java 异步结果交付失败: {error}");
    }
}

#[derive(Clone)]
pub(super) struct Host(Arc<JavaRef>);

pub(super) enum Events {
    None,
    Model(FrameSink),
    Tool(BoundCall),
    Rpc(tokio::sync::mpsc::Sender<wire::FrameEvent>),
    Http(openjiuwen_core::duplexagent::protocol::RpcCallbacks),
}

#[derive(Default)]
enum Cancellation {
    #[default]
    Waiting,
    Bound(Arc<JavaRef>),
    Requested(String),
    Sent,
}

struct Ticket {
    result: Mutex<Option<oneshot::Sender<PortResult<Value>>>>,
    live: Option<Live>,
    events: Events,
    cancellation: Mutex<Cancellation>,
}

impl Ticket {
    fn resolve(&self, value: PortResult<Value>) {
        if let (Events::Http(stream), Err(reason)) = (&self.events, &value) {
            stream.fail(wire::invalid(reason));
        }
        let tx = lock(&self.result).take();
        if let Some(tx) = tx {
            let _ = tx.send(value);
        }
    }

    fn cancel(&self, reason: String) {
        let mut state = lock(&self.cancellation);
        match std::mem::replace(&mut *state, Cancellation::Sent) {
            Cancellation::Waiting => *state = Cancellation::Requested(reason),
            Cancellation::Bound(handler) => {
                drop(state);
                TOKIO_RUNTIME.spawn_blocking(move || consume(&handler, &reason));
            }
            prior => *state = prior,
        }
    }

    fn bind(&self, handler: Arc<JavaRef>) {
        let mut state = lock(&self.cancellation);
        match std::mem::replace(&mut *state, Cancellation::Sent) {
            Cancellation::Waiting => *state = Cancellation::Bound(handler),
            Cancellation::Requested(reason) => {
                drop(state);
                consume(&handler, &reason);
            }
            prior => *state = prior,
        }
    }
}

pub(super) struct Pending {
    id: i64,
    rx: oneshot::Receiver<PortResult<Value>>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        remove(self.id);
    }
}

impl Pending {
    pub(super) fn active(&self) -> bool {
        get::<Ticket>(self.id).is_ok_and(|ticket| ticket.live.as_ref().is_some_and(Live::active))
    }

    pub(super) fn cancel(&self, reason: String) {
        if let Ok(ticket) = get::<Ticket>(self.id) {
            ticket.cancel(reason);
        }
    }

    pub(super) async fn result<T: DeserializeOwned>(&mut self) -> PortResult<T> {
        let value = (&mut self.rx)
            .await
            .map_err(|_| PortError::invalid("host disconnected"))??;
        decode(value).map_err(PortError::invalid)
    }
}

impl Host {
    pub(super) fn optional(env: &mut JNIEnv, port: JObject) -> BridgeResult<Option<Self>> {
        if port.is_null() {
            return Ok(None);
        }
        retain(env, port).map(|r| Some(Self(r)))
    }

    pub(super) fn required(port: Option<Self>) -> BridgeResult<Self> {
        port.ok_or_else(|| "missing Java port".into())
    }

    fn dispatch(&self, id: i64, op: &str, args: Value) -> BridgeResult<()> {
        java(|env, class| {
            let name = JObject::from(env.new_string(op)?);
            let body = JObject::from(env.new_string(args.to_string())?);
            env.call_static_method(
                class,
                "dispatch",
                "(Lcom/openjiuwen/jni/JniSession$Port;JLjava/lang/String;Ljava/lang/String;)V",
                &[
                    JValue::Object(self.0.inner.as_obj()),
                    JValue::Long(id),
                    JValue::Object(&name),
                    JValue::Object(&body),
                ],
            )?;
            Ok(())
        })
    }

    pub(super) fn now<T: DeserializeOwned>(&self, op: &str, args: Value) -> PortResult<T> {
        let response = java(|env, class| {
            let name = JObject::from(env.new_string(op)?);
            let body = JObject::from(env.new_string(args.to_string())?);
            let raw = env.call_static_method(class, "dispatchNow",
                "(Lcom/openjiuwen/jni/JniSession$Port;Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                &[JValue::Object(self.0.inner.as_obj()), JValue::Object(&name), JValue::Object(&body)])?.l()?;
            Ok(extract_jstring(env, JString::from(raw)))
        }).map_err(PortError::invalid)?;
        let mut data: Value =
            serde_json::from_str(&response).map_err(|e| PortError::invalid(e.to_string()))?;
        if let Some(value) = data.get_mut("value") {
            decode(value.take()).map_err(PortError::invalid)
        } else {
            Err(failure(data))
        }
    }

    pub(super) fn rpc_trace(&self, stage: &str, event: &Value) {
        // 宿主的请求前观察器可在测试环境等待外部信号，不能长期占用异步调度线程。
        tokio::task::block_in_place(|| {
            let _ = self.now::<()>("rpcTrace", json!({"stage":stage,"event":event}));
        });
    }

    pub(super) fn begin(
        &self,
        op: &'static str,
        args: Value,
        live: Option<Live>,
        events: Events,
    ) -> Pending {
        let (tx, rx) = oneshot::channel();
        let id = store(Ticket {
            result: Mutex::new(Some(tx)),
            live,
            events,
            cancellation: Mutex::default(),
        });
        let host = self.clone();
        TOKIO_RUNTIME.spawn_blocking(move || {
            if let Ok(ticket) = get::<Ticket>(id) {
                if let Err(error) = host.dispatch(id, op, args) {
                    ticket.resolve(Err(PortError::invalid(error)));
                }
            }
        });
        Pending { id, rx }
    }

    pub(super) async fn call<T: DeserializeOwned>(
        &self,
        op: &'static str,
        args: Value,
        live: Option<Live>,
    ) -> PortResult<T> {
        self.begin(op, args, live, Events::None).result().await
    }

    pub(super) fn task(&self, op: &'static str, args: Value, events: Events) -> Handle {
        let mut pending = self.begin(op, args, None, events);
        let id = pending.id;
        Handle::new(
            move |reason| {
                if let Ok(ticket) = get::<Ticket>(id) {
                    ticket.cancel(reason);
                }
            },
            async move {
                match pending.result().await {
                    Ok(receipt) => receipt,
                    Err(error) => {
                        let reason = error.to_string();
                        if let Ok(ticket) = get::<Ticket>(id) {
                            match &ticket.events {
                                Events::Model(sink) => {
                                    sink.fail(&reason, false);
                                }
                                Events::Tool(bound) => {
                                    let mut report =
                                        Report::new(ReportKind::Failed, format!("host-{id}"), "{}");
                                    report.evidence = SendEvidence::Unknown;
                                    bound.report(report);
                                }
                                _ => {}
                            }
                        }
                        Receipt::new(format!("host-{id}"), "FAILED", reason, 0)
                    }
                }
            },
        )
    }
}

fn failure(value: Value) -> PortError {
    if let Some(payload) = value["rejected"].as_str() {
        return PortError::ToolRejected(payload.to_owned());
    }
    let reason = value["reason"]
        .as_str()
        .unwrap_or("host callback failed")
        .to_owned();
    if value["stop"] == true {
        return PortError::RoundStop {
            reason,
            safe: field(&value, "safe").unwrap_or(None),
        };
    }
    PortError::invalid(reason)
}

pub(super) extern "system" fn respond(
    mut env: JNIEnv,
    _: JClass,
    key: jlong,
    success: jboolean,
    data: JString,
) {
    if let Ok(ticket) = get::<Ticket>(key) {
        let value = params(&mut env, data).map_err(PortError::invalid);
        ticket.resolve(if success != 0 {
            value
        } else {
            value.and_then(|v| Err(failure(v)))
        });
    }
}

pub(super) extern "system" fn live(_: JNIEnv, _: JClass, key: jlong) -> jboolean {
    let Ok(ticket) = get::<Ticket>(key) else {
        return 0;
    };
    ticket
        .live
        .as_ref()
        .map_or_else(|| lock(&ticket.result).is_some(), Live::active)
        .into()
}

pub(super) extern "system" fn on_cancel(mut env: JNIEnv, _: JClass, key: jlong, handler: JObject) {
    guarded(&mut env, |env| {
        let handler = retain(env, handler)?;
        match get::<Ticket>(key) {
            Ok(ticket) => ticket.bind(handler),
            Err(_) => consume(&handler, "closed"),
        }
        Ok(())
    });
}

// 物理任务结束与回执端口寿命不同。宿主保留的迟到结果仍应交给原邮箱去重，
// 不能重路由到新代际，也不能一直持有整个任务票据及其 Java 取消句柄。
pub(super) fn bind_reports(ticket: i64) -> BridgeResult<i64> {
    let pending = get::<Ticket>(ticket)?;
    match &pending.events {
        Events::Tool(bound) => Ok(store(bound.clone())),
        _ => Err("missing bound tool call".into()),
    }
}

pub(super) fn event(key: i64, op: &str, args: Value) -> BridgeResult<Value> {
    let Ok(ticket) = get::<Ticket>(key) else {
        if op.starts_with("http") || op.starts_with("rpc") {
            return Ok(Value::Null);
        }
        return encode(Receipt::new("callback", "CLOSED", "expired", 0));
    };
    match (&ticket.events, op) {
        (Events::Model(sink), "frame") => encode(sink.accept(decode(args)?)),
        (Events::Model(sink), "fail") => encode(sink.fail(
            field::<String>(&args, "reason")?,
            field(&args, "retryable")?,
        )),
        (Events::Rpc(tx), "rpcResult" | "rpcSent") => {
            let event = if op == "rpcSent" {
                wire::FrameEvent::Sent
            } else {
                let text: String = decode(args)?;
                wire::FrameEvent::Result(serde_json::from_str(&text).map_err(|e| e.to_string())?)
            };
            tx.try_send(event)
                .map_err(|_| "RPC response backlog exceeded")?;
            Ok(Value::Null)
        }
        (Events::Http(stream), _) => {
            match op {
                "httpData" => stream.data(decode::<String>(args)?),
                "httpError" => stream.fail(wire::parse_error(&args)?),
                "httpComplete" => stream.complete(),
                _ => return Err("invalid HTTP event".into()),
            }
            Ok(Value::Null)
        }
        _ => Err(format!("invalid stream callback {op}")),
    }
}
