//! MCP 发现、策略与执行。令牌只经宿主认证端口传递，业务结果沿原调用的 BoundCall 返回。

use super::*;
use openjiuwen_core::duplexagent::protocol::*;

fn route(value: &Value, host: Host) -> BridgeResult<McpRoute> {
    let endpoint: String = field(value, "address")?;
    let mut route = McpRoute::new(
        endpoint.parse().map_err(|_| "invalid MCP endpoint")?,
        field::<String>(value, "name")?,
        field(value, "session")?,
    );
    route.headers = field(value, "headers")?;
    route.task = field(value, "task")?;
    route.working_text = field::<Option<String>>(value, "workingText")?.unwrap_or_default();
    route.stateless_version = field(value, "statelessVersion")?;
    route.metadata = field(value, "metadata")?;
    route.task_ttl_ms = field(value, "taskTtlMs")?;
    if let Some(command) = value.get("stop") {
        let address: String = field(command, "address")?;
        let stop = McpStop::new(
            address.parse().map_err(|_| "invalid MCP stop endpoint")?,
            field(command, "headers")?,
            field::<String>(command, "name")?,
            field(command, "arguments")?,
        )
        .map_err(|e| e.to_string())?;
        route.stop = Some(stop.with_acceptance(move |result| {
            host.now("acceptStop", json!({"result":result.to_string()}))
                .ok()
                .flatten()
        }));
    }
    Ok(route)
}

pub(super) fn start(host: Host, mut args: Value) -> BridgeResult<Handle> {
    let wire = wire::transport(field(&args, "wire")?)?;
    let execution: Execution = field(&args, "execution")?;
    let mut policies = HashMap::new();
    if let Some(policy) = field(&args, "policy")? {
        policies.insert(execution.call.name.clone(), policy);
    }
    let channel = bound(host.clone());
    let data = args["route"].take();
    let diagnostic = host.clone();
    let control = host.clone();
    let messages = host.clone();
    let adapter = McpCallAdapter::new(
        policies,
        move |_| route(&data, host.clone()).map_err(wire::invalid),
        wire,
    );
    let adapter = if let Some([queued, running, resumed]) =
        field::<Option<[String; 3]>>(&args, "statusTokens")?
    {
        let mut policy = McpTaskStatusMessagePolicy::new(&queued, &running, &resumed)
            .map_err(|e| e.to_string())?;
        if args["customTokens"] == true {
            policy = policy.with_token_extractor(move |message| {
                messages
                    .now::<Option<String>>("statusToken", json!({"message":message}))
                    .ok()
                    .flatten()
            });
        }
        adapter.with_status_messages(policy)
    } else {
        adapter
    };
    let adapter = if args["controlAuth"] == true {
        adapter.with_control_auth(move |_| {
            let headers = control.clone();
            let invalidate = control.clone();
            McpControlAuth::new(
                move || headers.now("controlHeaders", json!({})).ok(),
                move || invalidate.now("invalidateControl", json!({})).ok(),
            )
        })
    } else {
        adapter
    };
    let adapter = if field(&args, "tracing")? {
        adapter.with_rpc_observer(move |stage, event| diagnostic.rpc_trace(stage, event))
    } else {
        adapter
    };
    Ok(adapter.execute(execution, channel))
}

fn discovery(response: McpDiscovery) -> BridgeResult<Value> {
    let tools: Vec<_> = response.tools.iter().map(McpToolDescriptor::raw).collect();
    let json = serde_json::to_string(&tools).map_err(|e| e.to_string())?;
    Ok(json!({"toolsJson":json,"statelessVersion":response.stateless_version}))
}

pub(super) async fn catalog(wire: Arc<wire::Wire>, op: &str, args: Value) -> BridgeResult<Value> {
    let adapter = Arc::new(McpCallAdapter::new(
        HashMap::new(),
        |_| Err(wire::invalid("catalog has no tool route")),
        wire.0.clone(),
    ));
    let endpoint: String = field(&args, "address")?;
    let address = endpoint.parse().map_err(|_| "invalid MCP endpoint")?;
    let headers = field(&args, "headers")?;
    let metadata = field(&args, "metadata")?;
    if op == "discover" {
        let result = adapter
            .discover(&address, &headers, metadata, field(&args, "remaining")?)
            .await;
        return discovery(result.map_err(|e| e.to_string())?);
    }
    let filters = args["filters"].as_object().ok_or("invalid MCP filters")?;
    let mut ordered = Vec::with_capacity(filters.len());
    for (name, value) in filters {
        let value = value.as_str().ok_or("invalid MCP filter value")?;
        ordered.push((name.clone(), value.to_owned()));
    }
    let catalog = McpCatalog::with_ordered_filters(adapter, address, headers, ordered, metadata);
    if op == "probe" {
        return encode(catalog.probe().await.map_err(|e| e.to_string())?);
    }
    let version: String = field(&args, "version")?;
    discovery(catalog.list(&version).await.map_err(|e| e.to_string())?)
}

pub(super) fn sync(op: &str, args: Value) -> BridgeResult<Value> {
    match op {
        "prepare" => encode(McpPayload::prepare(
            &args["schema"],
            &field::<String>(&args, "json")?,
        )),
        "mcpResult" => {
            let text: String = decode(args)?;
            let data = serde_json::from_str(&text).map_err(|_| "invalid MCP result")?;
            let result = McpResult::parse(&data);
            Ok(
                json!({"structured":result.structured.map(|v|v.to_string()),"singleText":result.single_text}),
            )
        }
        "deduplication" => {
            let descriptor = McpToolDescriptor::parse(args).map_err(|e| e.to_string())?;
            encode(descriptor.supports_deduplication())
        }
        "usesTasks" => {
            let tool = args["tool"].as_object().ok_or("missing tool descriptor")?;
            encode(McpCallAdapter::uses_tasks(
                tool,
                field(&args, "preference")?,
            ))
        }
        "taskTtl" => encode(McpCallAdapter::task_ttl(&args).map_err(|e| e.to_string())?),
        _ => Err(format!("unknown MCP operation {op}")),
    }
}
