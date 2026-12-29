//! 每个 Scope 一份客户端。release 后在途任务持有旧对象，迟到版本不会写入新会话。
use super::{a2a_task_stream::A2aTaskStream, *};
use uuid::Uuid;
pub(super) type Release = dyn Fn(&str) + Send + Sync;

struct Pin {
    address: Url,
    link: String,
    users: usize,
}

#[derive(Default)]
pub(super) struct A2aRemoteClient {
    confirmed: Mutex<HashMap<String, u64>>,
    pins: Mutex<HashMap<String, Pin>>,
}
impl A2aRemoteClient {
    fn acquire(
        self: &Arc<Self>,
        route: &A2aRoute,
        attempt: &ProtocolAttempt,
        release: Arc<Release>,
    ) -> (Url, String) {
        let remote = route.remote.clone();
        let mut pins = lock(&self.pins);
        let pin = pins.entry(remote.clone()).or_insert_with(|| Pin {
            address: route.candidate(),
            link: Uuid::new_v4().to_string(),
            users: 0,
        });
        pin.users += 1;
        let target = (pin.address.clone(), pin.link.clone());
        drop(pins);
        let client = self.clone();
        attempt.after_io(move || {
            let mut pins = lock(&client.pins);
            let Some(pin) = pins.get_mut(&remote) else {
                return;
            };
            pin.users -= 1;
            if pin.users != 0 {
                return;
            }
            let group = pin.link.clone();
            pins.remove(&remote);
            drop(pins);
            release(&group);
        });
        target
    }
}

impl A2aRemoteClient {
    pub(super) async fn send(
        self: Arc<Self>,
        attempt: Arc<ProtocolAttempt>,
        call: RemoteCall,
        message: RemoteMessage,
        stream: bool,
        release: Arc<Release>,
    ) -> RpcResult<()> {
        call.validate()?;
        let mut route = message.route;
        route.validate()?;
        let (address, link) = self.acquire(&route, &attempt, release);
        let confirmed = lock(&self.confirmed)
            .get(&route.remote)
            .copied()
            .unwrap_or_default()
            .max(message.min_revision);
        let params = route.message(&call, attempt.remaining()?, confirmed);
        // 路由不应覆盖调用身份，控制请求也不能继承发送消息的幂等键。
        route
            .headers
            .retain(|key, _| !key.eq_ignore_ascii_case("Idempotency-Key"));
        set_header(&mut route.headers, AFFINITY, link);
        let remote = route.remote;
        let confirm = move |revision| {
            let mut confirmed = lock(&self.confirmed);
            let value = confirmed.entry(remote.clone()).or_default();
            *value = (*value).max(revision);
        };
        A2aTaskStream::new(
            attempt,
            call,
            address,
            route.headers,
            Box::new(confirm),
            route.observer,
        )
        .send(params, stream)
        .await
    }
}
impl A2aRoute {
    fn message(&self, execution: &RemoteCall, remaining: Duration, confirmed: u64) -> Value {
        let mut session = self.session.clone();
        session["sessionId"] = json!(execution.scope.session_id);
        session["deviceId"] = json!(execution.scope.device_id);
        if text(&session, "messageId").trim().is_empty() {
            session["messageId"] = json!(execution.operation_key);
        }
        let mut metadata = self.metadata.clone();
        metadata["session"] = session;
        metadata["remainingMs"] = json!(remaining.as_millis().clamp(1, i64::MAX as u128) as i64);
        metadata["callId"] = json!(execution.call_id);
        metadata["minRevision"] = json!(confirmed);
        json!({"message":{"role":"ROLE_USER","contextId":execution.scope.session_id,
            "messageId":execution.operation_key,"parts":[{"text":self.query}],"metadata":metadata}})
    }
}
