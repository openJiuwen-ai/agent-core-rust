//! Opt-in, loopback-only validation bridge to the real Feishu service.
//! Never use as a deployment component. No credentials or event bodies are logged.
use axum::{
    body::{to_bytes, Body},
    extract::{Request, State},
    http::{header, StatusCode},
    response::Response,
    routing::any,
    Router,
};
use futures::{SinkExt, StreamExt};
use prost::Message;
use serde_json::{json, Value};
use std::{collections::HashMap, path::PathBuf, sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::Mutex};
use tokio_tungstenite::connect_async;

#[derive(Clone, PartialEq, Message)]
struct AckInspection {
    #[prost(int32, tag = "4")]
    method: i32,
    #[prost(bytes = "vec", optional, tag = "8")]
    payload: Option<Vec<u8>>,
}

fn observe_ack(message: &tokio_tungstenite::tungstenite::Message) {
    if let tokio_tungstenite::tungstenite::Message::Binary(bytes) = message {
        if let Ok(frame) = AckInspection::decode(bytes.as_ref()) {
            if frame.method == 1 {
                if let Ok(payload) =
                    serde_json::from_slice::<Value>(frame.payload.as_deref().unwrap_or_default())
                {
                    if let Some(code) = payload["code"].as_i64() {
                        println!("validation event ACK code: {code}");
                    }
                }
            }
        }
    }
}

#[derive(Clone)]
struct Bridge {
    client: reqwest::Client,
    endpoints: Arc<Mutex<HashMap<String, String>>>,
    ws_address: String,
    trigger: PathBuf,
}

async fn forward(State(bridge): State<Bridge>, request: Request) -> Response {
    match forward_inner(bridge, request).await {
        Ok(response) => response,
        Err(()) => Response::builder()
            .status(StatusCode::BAD_GATEWAY)
            .body(Body::from("validation bridge unavailable"))
            .unwrap(),
    }
}

async fn forward_inner(bridge: Bridge, request: Request) -> Result<Response, ()> {
    let path = request.uri().path();
    // Fixed upstream, bounded routes and body; never an arbitrary URL proxy.
    if !matches!(
        path,
        "/callback/ws/endpoint" | "/open-apis/auth/v3/tenant_access_token/internal"
    ) && !path.starts_with("/open-apis/im/v1/messages")
    {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Body::empty())
            .map_err(|_| ());
    }
    let endpoint = path == "/callback/ws/endpoint";
    let uri = request
        .uri()
        .path_and_query()
        .ok_or(())?
        .as_str()
        .to_owned();
    let method = request.method().clone();
    let headers = request.headers().clone();
    let bytes = to_bytes(request.into_body(), 2 * 1024 * 1024)
        .await
        .map_err(|_| ())?;
    let mut outgoing = bridge
        .client
        .request(method, format!("https://open.feishu.cn{uri}"));
    for name in [
        header::AUTHORIZATION,
        header::CONTENT_TYPE,
        header::HeaderName::from_static("locale"),
    ] {
        if let Some(value) = headers.get(&name) {
            outgoing = outgoing.header(name, value);
        }
    }
    let response = outgoing.body(bytes).send().await.map_err(|_| ())?;
    let status = response.status();
    let retry = response.headers().get(header::RETRY_AFTER).cloned();
    let content_type = response.headers().get(header::CONTENT_TYPE).cloned();
    let mut bytes = response.bytes().await.map_err(|_| ())?.to_vec();
    if endpoint && status.is_success() {
        let mut value: Value = serde_json::from_slice(&bytes).map_err(|_| ())?;
        if value["code"] == 0 {
            let upstream = value["data"]["URL"].as_str().ok_or(())?.to_owned();
            let url = reqwest::Url::parse(&upstream).map_err(|_| ())?;
            if url.scheme() != "wss" || !url.username().is_empty() || url.password().is_some() {
                return Err(());
            }
            let service = url
                .query_pairs()
                .find(|(k, _)| k == "service_id")
                .map(|(_, v)| v.into_owned())
                .ok_or(())?;
            let ticket = uuid::Uuid::new_v4().to_string();
            bridge
                .endpoints
                .lock()
                .await
                .insert(ticket.clone(), upstream);
            value["data"]["URL"] = json!(format!(
                "ws://{}/{}?service_id={}",
                bridge.ws_address, ticket, service
            ));
            bytes = serde_json::to_vec(&value).map_err(|_| ())?;
        }
    }
    let mut result = Response::builder().status(status);
    if let Some(value) = content_type {
        result = result.header(header::CONTENT_TYPE, value);
    }
    if let Some(value) = retry {
        result = result.header(header::RETRY_AFTER, value);
    }
    result.body(Body::from(bytes)).map_err(|_| ())
}

#[allow(clippy::result_large_err)] // tungstenite's handshake callback fixes this error type.
async fn socket(bridge: Bridge, stream: tokio::net::TcpStream) -> Result<(), ()> {
    let ticket = Arc::new(std::sync::Mutex::new(String::new()));
    let selected = ticket.clone();
    let mut local = tokio_tungstenite::accept_hdr_async(
        stream,
        move |request: &tokio_tungstenite::tungstenite::handshake::server::Request, response| {
            *selected.lock().unwrap() = request.uri().path().trim_start_matches('/').to_owned();
            Ok(response)
        },
    )
    .await
    .map_err(|_| ())?;
    let key = ticket.lock().unwrap().clone();
    let url = bridge.endpoints.lock().await.remove(&key).ok_or(())?;
    let (mut remote, _) = connect_async(url).await.map_err(|_| ())?;
    println!("validation upstream bridge connected");
    loop {
        tokio::select! {
            message = local.next() => match message {
                Some(Ok(message)) => {
                    observe_ack(&message);
                    remote.send(message).await.map_err(|_| ())?;
                },
                _ => return Ok(()),
            },
            message = remote.next() => match message {
                Some(Ok(message)) => local.send(message).await.map_err(|_| ())?,
                _ => return Ok(()),
            },
            _ = tokio::time::sleep(Duration::from_millis(100)) => {
                if bridge.trigger.exists() {
                    std::fs::remove_file(&bridge.trigger).map_err(|_| ())?;
                    // Drop both sockets without Close: a transport failure, not Host restart.
                    println!("validation fault injected: active WebSocket bridge dropped");
                    return Ok(());
                }
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() != 1 {
        return Err("usage: feishu_fault_proxy <disconnect-trigger-file>".into());
    }
    let trigger = std::path::absolute(&args[0])?;
    if trigger.exists() {
        return Err("remove stale trigger before starting".into());
    }
    let http = TcpListener::bind("127.0.0.1:0").await?;
    let ws = TcpListener::bind("127.0.0.1:0").await?;
    let bridge = Bridge {
        client: reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .build()?,
        endpoints: Default::default(),
        ws_address: ws.local_addr()?.to_string(),
        trigger,
    };
    println!("validation loopback API: http://{}", http.local_addr()?);
    let sockets = bridge.clone();
    let task = tokio::spawn(async move {
        while let Ok((stream, _)) = ws.accept().await {
            let state = sockets.clone();
            tokio::spawn(async move {
                if socket(state, stream).await.is_err() {
                    eprintln!("validation bridge closed");
                }
            });
        }
    });
    axum::serve(
        http,
        Router::new().fallback(any(forward)).with_state(bridge),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await?;
    task.abort();
    Ok(())
}
