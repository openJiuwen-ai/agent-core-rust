//! 跨线程回调只保存 GlobalRef。票据跟随等待方的 future，超时、取消和正常完成都回收。

use super::*;
use jni::objects::JValue;
use tokio::sync::oneshot;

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

#[derive(Clone)]
pub(super) struct Host(Arc<JavaRef>);

pub(super) enum Events {
    None,
    RejectionMatcher,
    #[cfg(any(feature = "l2", feature = "full"))]
    Model(FrameSink),
    #[cfg(any(feature = "l2", feature = "full"))]
    Tool(BoundCall),
    #[cfg(any(feature = "l2", feature = "full"))]
    Rpc(tokio::sync::mpsc::Sender<wire::FrameEvent>),
    #[cfg(any(feature = "l2", feature = "full"))]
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
    #[cfg(any(feature = "l2", feature = "full"))]
    live: Option<Live>,
    events: Events,
    cancellation: Mutex<Cancellation>,
}

impl Ticket {
    fn resolve(&self, value: PortResult<Value>) {
        #[cfg(any(feature = "l2", feature = "full"))]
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
        // 先摘除票据，释放表锁后再通知 Java，防止取消回调重入时占住全局表。
        let entry = lock(&RESOURCES).remove(&self.id);
        if let Ok(ticket) = typed::<Ticket>(entry) {
            if matches!(ticket.events, Events::RejectionMatcher) && lock(&ticket.result).is_some() {
                ticket.cancel("round ended".into());
            }
        }
    }
}

impl Pending {
    #[cfg(any(feature = "l2", feature = "full"))]
    pub(super) fn id(&self) -> i64 {
        self.id
    }

    #[cfg(any(feature = "l2", feature = "full"))]
    pub(super) fn active(&self) -> bool {
        get::<Ticket>(self.id).is_ok_and(|ticket| ticket.live.as_ref().is_some_and(Live::active))
    }

    #[cfg(any(feature = "l2", feature = "full"))]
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

#[derive(serde::Deserialize)]
#[serde(tag = "outcome", rename_all = "SCREAMING_SNAKE_CASE")]
enum Matched {
    Hit {
        answer: Answer,
        #[serde(rename = "coveredIds")]
        covered_ids: std::collections::HashSet<String>,
    },
    Miss,
    Deny {
        answer: Option<Answer>,
    },
}

#[async_trait::async_trait]
impl Matcher for Host {
    async fn match_input(&self, round: RoundInput) -> PortResult<Match> {
        self.match_round(None, round).await
    }
}

impl Host {
    pub(super) async fn match_round(
        &self,
        name: Option<&str>,
        round: RoundInput,
    ) -> PortResult<Match> {
        let mut args = json!({"round":round});
        let events = if let Some(id) = name {
            args["name"] = json!(id);
            Events::None
        } else {
            Events::RejectionMatcher
        };
        let result = self.begin("match", args, None, events).result().await?;
        Ok(match result {
            Matched::Hit {
                answer,
                covered_ids,
            } => Match::Hit {
                answer,
                covered_ids,
            },
            Matched::Miss => Match::Miss,
            Matched::Deny { answer } => Match::Deny(answer),
        })
    }

    pub(super) fn optional(env: &mut JNIEnv, port: JObject) -> BridgeResult<Option<Self>> {
        if port.is_null() {
            return Ok(None);
        }
        retain(env, port).map(|r| Some(Self(r)))
    }

    #[cfg(any(feature = "l2", feature = "full"))]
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

    #[cfg(any(feature = "l2", feature = "full"))]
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

    #[cfg(any(feature = "l2", feature = "full"))]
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
        _live: Option<Live>,
        events: Events,
    ) -> Pending {
        let (tx, rx) = oneshot::channel();
        let id = store(Ticket {
            result: Mutex::new(Some(tx)),
            #[cfg(any(feature = "l2", feature = "full"))]
            live: _live,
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

    #[cfg(any(feature = "l2", feature = "full"))]
    pub(super) async fn call<T: DeserializeOwned>(
        &self,
        op: &'static str,
        args: Value,
        live: Option<Live>,
    ) -> PortResult<T> {
        self.begin(op, args, live, Events::None).result().await
    }

    #[cfg(any(feature = "l2", feature = "full"))]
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

#[cfg(any(feature = "l2", feature = "full"))]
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
#[cfg(any(feature = "l2", feature = "full"))]
pub(super) fn bind_reports(ticket: i64) -> BridgeResult<i64> {
    let pending = get::<Ticket>(ticket)?;
    match &pending.events {
        Events::Tool(bound) => Ok(store(bound.clone())),
        _ => Err("missing bound tool call".into()),
    }
}

#[cfg(any(feature = "l2", feature = "full"))]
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
                wire::FrameEvent::Result(serde_json::from_str(&text).unwrap_or(Value::Null))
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
