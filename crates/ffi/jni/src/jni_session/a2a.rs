//! A2A 委派、连接亲和、入站控制和任务发布均由 Core 维护。

use super::*;
use openjiuwen_core::duplexagent::protocol::*;

pub(super) fn create(args: Value, release: Host) -> BridgeResult<i64> {
    let key = field(&args, "wire")?;
    let diagnostic = release.clone();
    let adapter = A2aCallAdapter::new(
        HashMap::new(),
        |_| Err(wire::invalid("missing invocation route")),
        wire::transport(key)?,
    )
    .with_group_release(move |group| {
        if let Err(error) = release.now::<()>("releaseGroup", json!({"group":group})) {
            log::warn!("释放 A2A 连接组失败: {error}");
        }
    });
    let adapter = if field(&args, "tracing")? {
        adapter.with_rpc_observer(move |stage, event| diagnostic.rpc_trace(stage, event))
    } else {
        adapter
    };
    Ok(store(adapter))
}

fn route(data: Value, host: Host) -> BridgeResult<A2aRoute> {
    let address: String = field(&data, "address")?;
    let mut route = A2aRoute::new(
        field::<String>(&data, "remote")?,
        address.parse().map_err(|_| "invalid A2A address")?,
        field(&data, "session")?,
        field::<String>(&data, "query")?,
    );
    route.headers = field(&data, "headers")?;
    route.metadata = field(&data, "metadata")?;
    for uri in field::<Vec<String>>(&data, "instances")? {
        route
            .instances
            .push(uri.parse().map_err(|_| "invalid A2A instance")?);
    }
    if field(&data, "observe")? {
        route.observer = Some(Arc::new(move |frame| {
            let _ = host.now::<()>("observe", json!({"frame":frame.to_string()}));
        }));
    }
    Ok(route)
}

pub(super) fn start(host: Host, mut args: Value) -> BridgeResult<Handle> {
    let adapter = get::<A2aCallAdapter>(field(&args, "adapter")?)?;
    let channel = bound(host.clone());
    let data = args["route"].take();
    Ok(
        adapter.execute_with_route(field(&args, "execution")?, channel, move |_| {
            route(data, host).map_err(wire::invalid)
        }),
    )
}

pub(super) fn handler(key: i64) -> BridgeResult<i64> {
    let ingress = get::<A2aIngressAdapter>(key)?;
    Ok(store(A2aRpcHandler::new((*ingress).clone())))
}

pub(super) fn publisher(key: i64, host: Host) -> BridgeResult<i64> {
    let request = get::<A2aRpcRequest>(key)?;
    let publisher = request
        .publisher(move |event| {
            if let Err(reason) = host.now::<()>("event", json!({"event":event.to_string()})) {
                log::warn!("发布 A2A 消息失败: {reason}");
            }
        })
        .ok_or("missing A2A submission")?;
    Ok(store(publisher))
}

pub(super) async fn parse(handler: Arc<A2aRpcHandler>, args: Value) -> BridgeResult<Value> {
    let body: String = field(&args, "body")?;
    let request = handler.parse(&body, &field(&args, "headers")?).await;
    if let Some(response) = request.control() {
        return Ok(json!({"id":0, "control":response.to_string()}));
    }
    let send = request.send().ok_or("incomplete A2A request")?;
    let data = json!({"contextId":send.context_id,"messageId":send.message_id,"link":send.link,
        "metadataJson":send.metadata.to_string(),"query":send.query,"minimum":send.minimum,
        "deadline":send.deadline.saturating_duration_since(tokio::time::Instant::now()).as_nanos(),
        "stream":send.stream});
    Ok(json!({"id":store(request),"send":data}))
}

pub(super) async fn ingress(
    port: Arc<A2aIngressAdapter>,
    op: &str,
    args: Value,
) -> BridgeResult<Value> {
    if op == "ingressCancel" {
        let id: String = field(&args, "id")?;
        let reason: String = field(&args, "reason")?;
        let link: String = field(&args, "link")?;
        encode(port.cancel(&id, &reason, &link).await)
    } else {
        let reply = decode(args)?;
        encode(port.reply(reply).await.map_err(|e| e.to_string())?)
    }
}

pub(super) fn sync(key: i64, op: &str, args: Value) -> BridgeResult<Value> {
    match op {
        "rpc" => {
            let uri = A2aCallAdapter::rpc(&decode::<String>(args)?).map_err(|e| e.to_string())?;
            encode(uri.as_str())
        }
        "instances" => {
            let service = field::<Option<String>>(&args, "service")?
                .map(|s| s.parse())
                .transpose()
                .map_err(|_| "invalid A2A service")?;
            let addresses: Vec<String> = field(&args, "addresses")?;
            let urls = A2aCallAdapter::instances(&addresses, service.as_ref())
                .map_err(|e| e.to_string())?;
            encode(urls.iter().map(|url| url.as_str()).collect::<Vec<_>>())
        }
        "releaseScope" => {
            get::<A2aCallAdapter>(key)?.release(&decode(args)?);
            Ok(Value::Null)
        }
        "clearTasks" => {
            get::<A2aRpcHandler>(key)?.clear();
            Ok(Value::Null)
        }
        _ => publish(get::<A2aRpcPublisher>(key)?.as_ref(), op, args),
    }
}

fn publish(publisher: &A2aRpcPublisher, op: &str, args: Value) -> BridgeResult<Value> {
    let response = match op {
        "announce" => {
            publisher.announce(&decode::<String>(args)?);
            return Ok(Value::Null);
        }
        "publish" => {
            let metadata: String = field(&args, "metadata")?;
            let metadata =
                serde_json::from_str(&metadata).map_err(|_| "invalid response metadata")?;
            publisher
                .accept(
                    &field(&args, "reply")?,
                    &field::<String>(&args, "text")?,
                    metadata,
                )
                .map_err(|e| e.to_string())?;
            return Ok(Value::Null);
        }
        "terminal" => return encode(publisher.terminal().map(|v| v.to_string())),
        "completed" => publisher.completed(
            &field::<String>(&args, "address")?,
            &field::<String>(&args, "answer")?,
        ),
        "failure" => publisher.failure(&decode::<String>(args)?),
        "submissionFailed" => publisher.submission_failed(),
        _ => return Err(format!("unknown publisher operation {op}")),
    };
    encode(response.to_string())
}
