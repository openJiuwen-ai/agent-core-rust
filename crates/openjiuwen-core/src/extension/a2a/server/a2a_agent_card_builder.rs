//! A2A agent card builder + demo echo executor — mirrors Java
//! `A2aAgentCardBuilder` + `OpenJiuwenA2aServer`'s echo demo.

use std::net::SocketAddr;

use a2a::{
    A2AError, AgentCapabilities, AgentCard, AgentInterface, AgentProvider, AgentSkill, Artifact,
    Message, Part, Role, StreamResponse, Task, TaskArtifactUpdateEvent, TaskId, TaskState,
    TaskStatus, TaskStatusUpdateEvent, TRANSPORT_PROTOCOL_JSONRPC,
};
use a2a_server::{AgentExecutor, ExecutorContext};
use futures::stream::{BoxStream, StreamExt};

use crate::common::exception::{build_error, BaseError, StatusCode};
use crate::extension::a2a::sdk_agent_card_factory::default_capabilities;
use crate::extension::a2a::server::serve;
use crate::extension::a2a::{DEFAULT_INPUT_MODES, DEFAULT_OUTPUT_MODES};

/// Build an [`AgentCard`] from a JSON value passed across JNI (from the Java
/// `OpenJiuwenA2aServer`). Recognized fields:
/// - `name`, `description` (strings; name defaults to "agent")
/// - `version` (optional, defaults to the LF SDK version)
/// - `endpoint` (required: the JSON-RPC URL, e.g. `http://host:port/a2a/jsonrpc/`)
/// - `skills` (optional array of `{id,name,description,tags}`)
///
/// Capabilities advertise `streaming=true`. Constructing the card here (rather
/// than parsing a full protojson card) avoids the protojson `Part`/`Role` enum
/// pitfalls and lets Java pass a small plain-JSON object.
pub fn build_card_from_json(json: &serde_json::Value) -> Result<AgentCard, BaseError> {
    let name = json
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(crate::extension::a2a::common::a2a_constants::DEFAULT_AGENT_NAME)
        .to_string();
    let description = json
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let version = json
        .get("version")
        .and_then(|v| v.as_str())
        .unwrap_or(crate::extension::a2a::common::a2a_constants::DEFAULT_VERSION)
        .to_string();

    // supportedInterfaces (camelCase, local spec POJO) preferred; fall back to a
    // single `endpoint` string (echo/demo convenience) so existing callers keep
    // working. Stage B-1 ignores protocolVersion/tenant (AgentInterface::new
    // leaves them at defaults).
    let supported_interfaces =
        if let Some(arr) = json.get("supportedInterfaces").and_then(|v| v.as_array()) {
            arr.iter()
                .filter_map(|iface| {
                    let url = iface.get("url")?.as_str()?.to_string();
                    let protocol = iface
                        .get("protocolBinding")
                        .and_then(|v| v.as_str())
                        .unwrap_or(
                            crate::extension::a2a::common::a2a_constants::DEFAULT_PROTOCOL_BINDING,
                        )
                        .to_string();
                    Some(AgentInterface::new(url, protocol))
                })
                .collect::<Vec<_>>()
        } else {
            let endpoint = json
                .get("endpoint")
                .and_then(|v| v.as_str())
                .ok_or_else(|| {
                    build_error(
                        StatusCode::ParamError,
                        "agent card json missing 'endpoint' or 'supportedInterfaces'",
                    )
                })?
                .to_string();
            vec![AgentInterface::new(
                endpoint,
                crate::extension::a2a::common::a2a_constants::DEFAULT_PROTOCOL_BINDING,
            )]
        };

    // capabilities: streaming / pushNotifications / extendedAgentCard. When the
    // caller omits them, fall back to the shared SDK factory defaults (mirrors
    // Java `A2aSdkAgentCardFactory.defaultCapabilities`, so the published card
    // advertises `extendedAgentCard:false` exactly like the Java gold).
    let capabilities = if let Some(c) = json.get("capabilities") {
        AgentCapabilities {
            streaming: c.get("streaming").and_then(|v| v.as_bool()).or(Some(true)),
            push_notifications: c
                .get("pushNotifications")
                .and_then(|v| v.as_bool())
                .or(Some(false)),
            extensions: None,
            extended_agent_card: c.get("extendedAgentCard").and_then(|v| v.as_bool()),
        }
    } else {
        default_capabilities()
    };

    let default_input_modes = json
        .get("defaultInputModes")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_else(|| DEFAULT_INPUT_MODES.iter().map(|s| s.to_string()).collect());
    let default_output_modes = json
        .get("defaultOutputModes")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_else(|| DEFAULT_OUTPUT_MODES.iter().map(|s| s.to_string()).collect());

    let skills = json
        .get("skills")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| {
                    Some(AgentSkill {
                        id: s.get("id")?.as_str()?.to_string(),
                        name: s
                            .get("name")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        description: s
                            .get("description")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        tags: s
                            .get("tags")
                            .and_then(|v| v.as_array())
                            .map(|a| {
                                a.iter()
                                    .filter_map(|t| t.as_str().map(String::from))
                                    .collect()
                            })
                            .unwrap_or_default(),
                        examples: s.get("examples").and_then(|v| v.as_array()).map(|a| {
                            a.iter()
                                .filter_map(|t| t.as_str().map(String::from))
                                .collect()
                        }),
                        input_modes: s.get("inputModes").and_then(|v| v.as_array()).map(|a| {
                            a.iter()
                                .filter_map(|t| t.as_str().map(String::from))
                                .collect()
                        }),
                        output_modes: s.get("outputModes").and_then(|v| v.as_array()).map(|a| {
                            a.iter()
                                .filter_map(|t| t.as_str().map(String::from))
                                .collect()
                        }),
                        security_requirements: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let provider = json.get("provider").and_then(|p| {
        let organization = p
            .get("organization")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let url = p
            .get("url")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if organization.is_empty() && url.is_empty() {
            None
        } else {
            Some(AgentProvider { organization, url })
        }
    });
    let documentation_url = json
        .get("documentationUrl")
        .and_then(|v| v.as_str())
        .map(String::from);
    let icon_url = json
        .get("iconUrl")
        .and_then(|v| v.as_str())
        .map(String::from);

    // securitySchemes / securityRequirements / signatures: Stage B-1 leaves them
    // unset (Rust server doesn't enforce auth on the JSON-RPC path yet).
    Ok(AgentCard {
        name,
        description,
        version,
        supported_interfaces,
        capabilities,
        default_input_modes,
        default_output_modes,
        skills,
        provider,
        documentation_url,
        icon_url,
        security_schemes: None,
        security_requirements: None,
        signatures: None,
    })
}

/// Convenience: serve the demo [`EchoExecutor`] on `addr`, with its agent card
/// pointing at `endpoint_url` (the JSON-RPC URL clients should use).
pub async fn serve_echo(endpoint_url: &str, addr: SocketAddr) -> Result<(), BaseError> {
    crate::extension::a2a::server::serve(echo_agent_card(endpoint_url), EchoExecutor, addr).await
}

/// Build the demo echo agent card — one JSON-RPC interface at `endpoint_url`.
pub(crate) fn echo_agent_card(endpoint_url: &str) -> AgentCard {
    AgentCard {
        name: "rust-echo".to_string(),
        description: "Rust A2A echo server (demo) — echoes the query back as ".to_string()
            + "echo_chunk artifacts + a terminal echo_result",
        version: a2a::VERSION.to_string(),
        supported_interfaces: vec![AgentInterface::new(
            endpoint_url,
            TRANSPORT_PROTOCOL_JSONRPC,
        )],
        capabilities: AgentCapabilities {
            streaming: Some(true),
            push_notifications: Some(false),
            extensions: None,
            extended_agent_card: None,
        },
        default_input_modes: DEFAULT_INPUT_MODES.iter().map(|s| s.to_string()).collect(),
        default_output_modes: DEFAULT_OUTPUT_MODES.iter().map(|s| s.to_string()).collect(),
        skills: vec![],
        provider: None,
        documentation_url: None,
        icon_url: None,
        security_schemes: None,
        security_requirements: None,
        signatures: None,
    }
}

/// Demo executor that echoes the query back, streaming one `echo_chunk`
/// artifact per character then a terminal `echo_result` artifact, then a
/// `Task(Completed)`. Mirrors nav/pc's `_chunk`/`_result` convention so the
/// stage-1 client's `collect_final_text` filter is exercised end-to-end.
pub(crate) struct EchoExecutor;

impl AgentExecutor for EchoExecutor {
    fn execute(
        &self,
        ctx: ExecutorContext,
    ) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task_id: TaskId = ctx.task_id.clone();
        let context_id: String = ctx.context_id.clone();
        // The query text: take the first text part of the user message, or a
        // default. Echo it back char-by-char as chunks, then a result artifact.
        let query: String = ctx
            .message
            .as_ref()
            .and_then(|m| {
                m.parts
                    .iter()
                    .find_map(|p| p.as_text().map(|s| s.to_string()))
            })
            .unwrap_or_else(|| "<empty>".to_string());

        let reply = format!("echo: {query}");
        let total = reply.chars().count();

        // Build the full event list upfront: N chunk events + 1 result event +
        // 1 terminal Task(Completed). Simpler than flat_map closures (which
        // fight the borrow checker over task_id/context_id) and fine for a demo
        // — real agents stream from an async source.
        let mut events: Vec<Result<StreamResponse, A2AError>> = Vec::with_capacity(total + 2);
        for (i, ch) in reply.chars().enumerate() {
            events.push(Ok(StreamResponse::ArtifactUpdate(
                TaskArtifactUpdateEvent {
                    task_id: task_id.clone(),
                    context_id: context_id.clone(),
                    artifact: Artifact {
                        artifact_id: "echo_chunk".into(),
                        name: None,
                        description: None,
                        parts: vec![Part::text(ch.to_string())],
                        metadata: None,
                        extensions: None,
                    },
                    append: Some(true),
                    last_chunk: Some(i + 1 == total),
                    metadata: None,
                },
            )));
        }
        // Terminal echo_result artifact (full text) — what collect_final_text keeps.
        events.push(Ok(StreamResponse::ArtifactUpdate(
            TaskArtifactUpdateEvent {
                task_id: task_id.clone(),
                context_id: context_id.clone(),
                artifact: Artifact {
                    artifact_id: "echo_result".into(),
                    name: None,
                    description: None,
                    parts: vec![Part::text(reply)],
                    metadata: None,
                    extensions: None,
                },
                append: Some(false),
                last_chunk: Some(true),
                metadata: None,
            },
        )));
        // Terminal Task(Completed) — collect_final_text re-scans its artifacts.
        events.push(Ok(StreamResponse::Task(Task {
            id: task_id,
            context_id,
            status: TaskStatus {
                state: TaskState::Completed,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        })));

        Box::pin(futures::stream::iter(events))
    }

    fn cancel(&self, ctx: ExecutorContext) -> BoxStream<'static, Result<StreamResponse, A2AError>> {
        let task = Task {
            id: ctx.task_id,
            context_id: ctx.context_id,
            status: TaskStatus {
                state: TaskState::Canceled,
                message: None,
                timestamp: None,
            },
            artifacts: None,
            history: None,
            metadata: None,
        };
        Box::pin(futures::stream::once(async move {
            Ok(StreamResponse::Task(task))
        }))
    }
}
