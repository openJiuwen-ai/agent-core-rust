//! Model-call helpers extracted from
//! [`crate::duplexagent::react::react_loop::ReactLoop`].
//!
//! Mirrors Java `com.openjiuwen.core.duplexagent.react.reactloop.ReactModelInvoke`.
//! Holds `&Model` + `&ReactRuntimeConfig`; streaming side-effects are supplied
//! by the loop via callbacks so Stream support can move without changing this seam.

use std::collections::HashMap;
use std::pin::Pin;

use serde_json::{Map, Value};

use crate::context::model_context::ModelContext;
use crate::duplexagent::base::remote_tool_stream_tracker::RemoteToolStreamTracker;
use crate::duplexagent::react::react_runtime_config::ReactRuntimeConfig;
use crate::duplexagent::schema::message_stamper as stamper;
use crate::duplexagent::schema::react_round_context as rrc;
use crate::duplexagent::stream::agent_stream_session_support as stream_support;
use crate::models::chunk::AssistantMessageChunk;
use crate::models::message::{AssistantMessage, BaseMessage, ToolMessage};
use crate::models::model::Model;
use crate::models::tool_call::ToolCall;
use crate::tools::tool_info::ToolInfo;
use crate::session::stream::StreamMode;
use crate::agent_base::base_agent::BaseAgent;
use crate::agent_base::rail::{AgentCallbackContext, AgentCallbackEvent};
use crate::agent_base::react_config::ReActConfig;

use super::react_force_finish_support as force_finish;
use crate::duplexagent::session_bridge::Delivery;

use super::react_loop_stream_support as stream;
use super::react_loop_utils as utils;
use super::react_tool_invoke as tool_invoke;

pub(in crate::duplexagent) enum DeliveryMode<'a, 'b> {
    Speculative,
    Direct,
    Session(&'a mut Delivery<'b>),
}

/// Model + config view handed to the invoke helpers. Mirrors the Java
/// `ReactLoop` holding a `private final Model model` (the runtime config is
/// read for the streaming flag / system messages).
pub(crate) struct ModelInvoke<'r> {
    model: &'r Model,
    runtime_config: &'r ReactRuntimeConfig,
}

impl<'r> ModelInvoke<'r> {
    pub(crate) fn new(model: &'r Model, runtime_config: &'r ReactRuntimeConfig) -> Self {
        Self {
            model,
            runtime_config,
        }
    }

    /// Mirror Java `ReactLoop.buildPreviewMessages(ModelContext, String, AgentCallbackContext)`.
    pub(crate) fn build_preview_messages(
        &self,
        model_context: &ModelContext,
        deferred_query: Option<&str>,
    ) -> Vec<BaseMessage> {
        let mut preview_messages: Vec<BaseMessage> = build_system_messages(self.runtime_config);
        preview_messages.extend(model_context.get_messages().iter().cloned());
        if let Some(q) = deferred_query.filter(|q| !q.trim().is_empty()) {
            preview_messages.push(build_deferred_user_message(q));
        }
        preview_messages
    }

    /// Mirror Java `ReactLoop.prepareModelCallInputsQuery(...)`.
    pub(crate) fn prepare_model_call_inputs_query(
        &self,
        ctx: &mut AgentCallbackContext<'_>,
        model_context: &ModelContext,
        tools: &[ToolInfo],
        deferred_query: Option<&str>,
    ) {
        let preview = self.build_preview_messages(model_context, deferred_query);
        prepare_model_call_inputs(ctx, model_context, tools, &preview);
    }

    /// Mirror Java `ReactLoop.finalizeModelCallInputs(...)`.
    pub(crate) async fn finalize_model_call_inputs(
        &self,
        ctx: &mut AgentCallbackContext<'_>,
        model_context: &mut ModelContext,
        deferred_query: Option<&str>,
        staging_t: &[ToolMessage],
        ta_commit_round: i32,
        session_ua_atomicity_enabled: bool,
    ) {
        let mut inputs: crate::agent_base::rail::ModelCallInputs =
            match serde_json::from_value(ctx.inputs.clone()) {
                Ok(v) => v,
                Err(_) => return,
            };
        let system_messages = build_system_messages(self.runtime_config);
        let tools_vec: Vec<ToolInfo> = inputs
            .tools
            .clone()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| serde_json::from_value(v).ok())
            .collect();
        let mut kwargs = HashMap::new();
        let window = model_context
            .get_context_window(
                system_messages.clone(),
                tools_vec.clone(),
                None,
                None,
                &mut kwargs,
            )
            .await;
        let mut messages: Vec<Value> = window
            .get_messages()
            .into_iter()
            .map(|m| serde_json::to_value(&m).unwrap_or(Value::Null))
            .collect();
        if session_ua_atomicity_enabled && !staging_t.is_empty() {
            let stamped = stamper::stamp_list(
                &staging_t
                    .iter()
                    .map(|tm| tool_invoke::tool_message_to_base(tm))
                    .collect::<Vec<_>>(),
                rrc::current_task_id().as_deref().unwrap_or(""),
                ta_commit_round,
            );
            let ephemeral = stamper::mark_model_call_ephemeral_list(&stamped);
            messages.extend(
                ephemeral
                    .iter()
                    .map(|m| serde_json::to_value(m).unwrap_or(Value::Null)),
            );
        }
        if let Some(q) = deferred_query.filter(|q| !q.trim().is_empty()) {
            let user = build_deferred_user_message(q);
            messages.push(serde_json::to_value(&user).unwrap_or(Value::Null));
        }
        inputs.messages = messages;
        let window_tools = window.get_tool_list();
        inputs.tools = if window_tools.is_empty() {
            None
        } else {
            Some(
                window_tools
                    .iter()
                    .map(|t| serde_json::to_value(t).unwrap_or(Value::Null))
                    .collect(),
            )
        };
        ctx.inputs = serde_json::to_value(&inputs).unwrap_or(Value::Null);
    }
}

/// Free-function helpers so `react_loop.rs` can delegate without a `ModelInvoke`
/// instance when no model/config is at hand.

pub(crate) fn build_deferred_user_message(deferred_query: &str) -> BaseMessage {
    let task_id = rrc::current_task_id().unwrap_or_default();
    let mut user: BaseMessage = if rrc::is_background_completion_round() {
        stamper::stamp_background_completion_user(deferred_query, &task_id)
    } else {
        let ua_turn_seq = rrc::current_ua_turn_seq();
        if ua_turn_seq >= 0 {
            stamper::stamp_user(deferred_query, &task_id, ua_turn_seq)
        } else {
            stamper::stamp_user(deferred_query, &task_id, -1)
        }
    };
    stamper::mark_model_call_ephemeral(&mut user);
    user
}

pub(crate) fn build_system_messages(runtime_config: &ReactRuntimeConfig) -> Vec<BaseMessage> {
    let system_base = |prompt: &str| -> BaseMessage {
        BaseMessage {
            role: "system".to_string(),
            content: Value::String(prompt.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    };
    let is_remote = rrc::get_remote_delegation_progress_stage()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false);
    if is_remote {
        let prompt = runtime_config
            .remote_delegation_progress_system_prompt()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(super::react_round_policy::DEFAULT_REMOTE_DELEGATION_PROGRESS_SYSTEM_PROMPT);
        return vec![system_base(prompt)];
    }
    if rrc::is_background_completion_round() {
        return match runtime_config
            .background_completion_system_prompt()
            .filter(|s| !s.trim().is_empty())
        {
            Some(prompt) => vec![system_base(prompt)],
            None => Vec::new(),
        };
    }
    let system_prompt = runtime_config.system_prompt();
    if system_prompt.trim().is_empty() {
        Vec::new()
    } else {
        vec![system_base(system_prompt)]
    }
}

/// Mirror Java `ReactLoop.prepareModelCallInputs(ctx, modelContext, tools, previewMessages)`.
pub(crate) fn prepare_model_call_inputs(
    ctx: &mut AgentCallbackContext<'_>,
    _model_context: &ModelContext,
    tools: &[ToolInfo],
    preview_messages: &[BaseMessage],
) {
    let inputs = crate::agent_base::rail::ModelCallInputs {
        messages: preview_messages
            .iter()
            .map(|m| serde_json::to_value(m).unwrap_or(Value::Null))
            .collect(),
        tools: if tools.is_empty() {
            None
        } else {
            Some(
                tools
                    .iter()
                    .map(|t| serde_json::to_value(t).unwrap_or(Value::Null))
                    .collect(),
            )
        },
        model_context: None,
        response: None,
    };
    ctx.inputs = serde_json::to_value(&inputs).unwrap_or(Value::Null);
}

/// Mirror Java `ReactLoop.readModelCallResponse(ctx)`.
pub(crate) fn read_model_call_response(ctx: &AgentCallbackContext<'_>) -> Option<AssistantMessage> {
    let inputs: crate::agent_base::rail::ModelCallInputs =
        serde_json::from_value(ctx.inputs.clone()).ok()?;
    let response = inputs.response?;
    serde_json::from_value::<AssistantMessage>(response).ok()
}

/// Mirror Java `ReactLoop.bindModelCallId(ctx)`.
pub(crate) fn bind_model_call_id(ctx: &mut AgentCallbackContext<'_>) {
    crate::models::model_call_id_context::bind(&mut ctx.extra);
}

/// Mirror Java `ReactLoop.stampModelCallIteration(ctx, iteration)`.
pub(crate) fn stamp_model_call_iteration(ctx: &mut AgentCallbackContext<'_>, iteration: i32) {
    ctx.extra
        .insert("llm_iteration".to_string(), Value::from(iteration));
}

/// Mirror Java `ReactLoop.logLlmOutput(...)`.
pub(crate) fn log_llm_output(
    session: Option<&crate::session::agent_session::AgentSessionApi>,
    iteration_one_based: i32,
    from_pending_replay: bool,
    ai_message: &BaseMessage,
    valid_tool_calls: &[ToolCall],
    ctx: Option<&AgentCallbackContext<'_>>,
) {
    // Note: Java guards `aiMessage == null` inside `logLlmOutput`; the rust
    // call site (react_loop.rs) already does `if let Some(ai) = ...` so the
    // null case never reaches here. A non-null empty assistant message is still
    // logged (matches Java, which only early-returns on null).
    let model_call_id = ctx
        .and_then(|c| c.extra.get("model_call_id"))
        .map(|v| match v {
            Value::String(s) => s.clone(),
            v => v.to_string(),
        })
        .unwrap_or_default();
    crate::common::logging::Loggers::llm().info(&format!(
        "[LLM-OUTPUT] sessionId={}, iteration={}, model_call_id={}, from_pending={}, replay={}, content={}, toolCalls={}",
        // Java logs the raw nullable session id (null prints as "null").
        session.map(|s| s.session_id()).unwrap_or("null"),
        iteration_one_based,
        model_call_id,
        from_pending_replay,
        from_pending_replay,
        utils::preview(&ai_message.content_str()),
        utils::format_tool_calls(valid_tool_calls),
    ));
}

/// Mirror Java `ReactLoop.railedCallModel`. Prepare → finalize → railed invoke.
///
/// `speculative` selects the model body like Java's `ModelBodyInvoker`
/// argument: `false` = the loop body (streaming when the runtime/session
/// enables it, mirrors Java `this::invokeModelBody`); `true` = the plan-only
/// body (never streams, mirrors Java `this::invokeSpeculativeModelBody` used
/// by `invokePlanModelOnly`).
pub(in crate::duplexagent) async fn railed_call_model<'a>(
    model: &Model,
    runtime_config: &ReactRuntimeConfig,
    agent: Option<&'_ dyn BaseAgent>,
    ctx: &mut AgentCallbackContext<'a>,
    model_context: &mut ModelContext,
    tools: &[ToolInfo],
    config: &ReActConfig,
    session: Option<&crate::session::agent_session::AgentSessionApi>,
    event_emitter: Option<
        &crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter,
    >,
    stream_tracker: &mut RemoteToolStreamTracker,
    deferred_query: Option<&str>,
    staging_t: &[ToolMessage],
    ta_commit_round: i32,
    session_ua_atomicity_enabled: bool,
    delivery: DeliveryMode<'_, '_>,
) -> Result<Option<AssistantMessage>, String> {
    let mi = ModelInvoke::new(model, runtime_config);
    mi.prepare_model_call_inputs_query(ctx, model_context, tools, deferred_query);
    mi.finalize_model_call_inputs(
        ctx,
        model_context,
        deferred_query,
        staging_t,
        ta_commit_round,
        session_ua_atomicity_enabled,
    )
    .await;
    bind_model_call_id(ctx);
    publish_rail_context(model_context);
    match agent {
        Some(a) => {
            a.fire_callback_event(AgentCallbackEvent::BeforeModelCall, ctx)
                .await
        }
        None => ctx.set_event(AgentCallbackEvent::BeforeModelCall),
    }
    apply_rail_context(model_context);
    crate::agent_base::rail_writeback::apply_model_call_force_finish(ctx);
    let response = if ctx.has_force_finish_request() {
        None
    } else {
        let response = match delivery {
            DeliveryMode::Speculative => {
                invoke_speculative_model_body(
                    model,
                    runtime_config,
                    model_context,
                    tools,
                    config,
                    ctx,
                )
                .await
            }
            mode => {
                let delivery = match mode {
                    DeliveryMode::Session(target) => Some(target),
                    _ => None,
                };
                invoke_model_body(
                    model,
                    runtime_config,
                    model_context,
                    tools,
                    config,
                    session,
                    event_emitter,
                    stream_tracker,
                    ctx,
                    delivery,
                )
                .await
            }
        };
        let response = match response {
            Ok(response) => response,
            Err(e) => {
                let message = e.to_string();
                ctx.exception = Some(message.clone());
                publish_rail_context(model_context);
                match agent {
                    Some(a) => {
                        a.fire_callback_event(AgentCallbackEvent::OnModelException, ctx)
                            .await
                    }
                    None => ctx.set_event(AgentCallbackEvent::OnModelException),
                }
                apply_rail_context(model_context);
                ctx.exception = None;
                return Err(message);
            }
        };
        if let Ok(mut inputs) =
            serde_json::from_value::<crate::agent_base::rail::ModelCallInputs>(ctx.inputs.clone())
        {
            inputs.response = serde_json::to_value(&response).ok();
            ctx.inputs = serde_json::to_value(&inputs).unwrap_or(Value::Null);
        }
        Some(response)
    };
    publish_rail_context(model_context);
    match agent {
        Some(a) => {
            a.fire_callback_event(AgentCallbackEvent::AfterModelCall, ctx)
                .await
        }
        None => ctx.set_event(AgentCallbackEvent::AfterModelCall),
    }
    apply_rail_context(model_context);
    crate::agent_base::rail_writeback::apply_model_call_force_finish(ctx);
    let mut response = read_model_call_response(ctx).or(response);
    if let Some(ref mut msg) = response {
        super::super::cockpit_xml_aligner::align_assistant_message(msg);
        if let Ok(mut inputs) =
            serde_json::from_value::<crate::agent_base::rail::ModelCallInputs>(ctx.inputs.clone())
        {
            inputs.response = serde_json::to_value(&*msg).ok();
            ctx.inputs = serde_json::to_value(&inputs).unwrap_or(Value::Null);
        }
    }
    crate::models::model_call_id_context::clear();
    Ok(response)
}

/// Mirror java `ReactModelInvoke.toSingleChunk`: fold a non-streaming
/// `AssistantMessage` into ONE `AssistantMessageChunk` so the session OUTPUT /
/// A2A stream stays stream-shaped when the runtime does not stream.
fn to_single_chunk(message: &AssistantMessage) -> AssistantMessageChunk {
    AssistantMessageChunk {
        content: match &message.content {
            Value::String(s) => Some(s.clone()),
            Value::Null => None,
            other => Some(other.to_string()),
        },
        reasoning_content: message.reasoning_content.clone(),
        tool_calls: message.tool_calls.clone(),
        usage_metadata: message.usage_metadata.clone(),
        finish_reason: message.finish_reason.clone(),
        prompt_token_ids: message.prompt_token_ids.clone(),
        completion_token_ids: message.completion_token_ids.clone(),
        role: Some(message.role.clone()),
        name: None,
        ..AssistantMessageChunk::empty()
    }
}

/// Resolve the effective messages/tools for a model body invocation: prefer
/// the `ModelCallInputs` prepared by prepare/finalize (`ctx.inputs`); fall
/// back to preview messages built from the live context. Shared by the loop
/// and speculative model bodies — mirrors the Java `ReactLoop.invokeModelBody`
/// head, which both `invokeModelBody` / `invokeSpeculativeModelBody` run
/// through.
fn resolve_body_inputs(
    model: &Model,
    runtime_config: &ReactRuntimeConfig,
    model_context: &ModelContext,
    tools: &[ToolInfo],
    ctx: &AgentCallbackContext<'_>,
) -> (Vec<BaseMessage>, Vec<ToolInfo>) {
    if let Ok(inputs) =
        serde_json::from_value::<crate::agent_base::rail::ModelCallInputs>(ctx.inputs.clone())
    {
        if !inputs.messages.is_empty() {
            let msgs = inputs
                .messages
                .into_iter()
                .filter_map(|v| serde_json::from_value::<BaseMessage>(v).ok())
                .collect::<Vec<_>>();
            let tool_vec = inputs
                .tools
                .unwrap_or_default()
                .into_iter()
                .filter_map(|v| serde_json::from_value::<ToolInfo>(v).ok())
                .collect::<Vec<_>>();
            return (msgs, tool_vec);
        }
    }
    let mi = ModelInvoke::new(model, runtime_config);
    let msgs = mi.build_preview_messages(model_context, None);
    (msgs, tools.to_vec())
}

/// Mirror Java `ReactLoop.invokeSpeculativeModelBody`: the non-streaming model
/// body for the speculative plan-model path (`invokePlanModelOnly`). Java
/// passes `shouldStream=false, llmStreaming=false` into the shared body, so
/// this always uses the plain `model.invoke` — regardless of the runtime
/// streaming flag / session stream modes — and never touches the event
/// emitter or usage payload.
async fn invoke_speculative_model_body(
    model: &Model,
    runtime_config: &ReactRuntimeConfig,
    model_context: &ModelContext,
    tools: &[ToolInfo],
    config: &ReActConfig,
    ctx: &AgentCallbackContext<'_>,
) -> Result<AssistantMessage, crate::common::exception::BaseError> {
    let (messages, tool_list_owned) =
        resolve_body_inputs(model, runtime_config, model_context, tools, ctx);
    let tool_list: Option<&[ToolInfo]> = if tool_list_owned.is_empty() {
        None
    } else {
        Some(&tool_list_owned)
    };
    if let Some(result) = voice_handoff(model_context.session_id(), &messages).await {
        return result;
    }
    model.invoke(&config.model_name, &messages, tool_list).await
}

// 后台交接没有原始音频，继续使用宿主为该语音会话注册的文本 FC。
async fn voice_handoff(
    session_id: &str,
    messages: &[BaseMessage],
) -> Option<Result<AssistantMessage, crate::common::exception::BaseError>> {
    use crate::duplexagent::voice::registry;
    let session = registry::get_session(session_id)?;
    let voice = registry::VoiceTurnContext::text_only(session_id, &session);
    Some(registry::invoke_voice_round(&voice, messages).await)
}

/// Mirror Java `ReactLoop.invokeModelBody`. The actual model call — streaming
/// when the runtime enables it, sync otherwise.
async fn invoke_model_body(
    model: &Model,
    runtime_config: &ReactRuntimeConfig,
    model_context: &ModelContext,
    tools: &[ToolInfo],
    config: &ReActConfig,
    session: Option<&crate::session::agent_session::AgentSessionApi>,
    event_emitter: Option<
        &crate::duplexagent::stream::agent_stream_event_emitter::AgentStreamEventEmitter,
    >,
    stream_tracker: &mut RemoteToolStreamTracker,
    ctx: &AgentCallbackContext<'_>,
    mut delivery: Option<&mut Delivery<'_>>,
) -> Result<AssistantMessage, crate::common::exception::BaseError> {
    use crate::models::message::AssistantMessage;
    use futures::StreamExt;
    let (messages, tool_list_owned) =
        resolve_body_inputs(model, runtime_config, model_context, tools, ctx);
    let tool_list: Option<&[ToolInfo]> = if tool_list_owned.is_empty() {
        None
    } else {
        Some(&tool_list_owned)
    };
    // Session stream-shaped gate (java `shouldStreamModel(session)`): without
    // it the model is invoked synchronously and no chunk frames are emitted.
    if let Some(voice) = delivery.as_ref().and_then(|d| d.voice) {
        return crate::duplexagent::voice::registry::propose_voice_round(voice, &messages).await;
    }
    if delivery.is_none() {
        if let Some(result) = voice_handoff(model_context.session_id(), &messages).await {
            return result;
        }
    }
    let should_stream = session
        .map(|s| stream::should_stream_model(s))
        .unwrap_or(false);
    if !should_stream {
        return model.invoke(&config.model_name, &messages, tool_list).await;
    }
    // Runtime `llmStreaming` gate (java 4a754ace): when the session wants a
    // stream shape but the runtime does NOT stream (react.streaming=false),
    // issue a single non-streaming `model.invoke` (HTTP is_stream=false) and
    // synthesize ONE chunk so the OUTPUT / A2A stream stays stream-shaped.
    let llm_streaming = runtime_config.is_llm_streaming();
    if llm_streaming {
        if let Some(s) = session {
            stream_support::ensure_stream_modes(s, &[StreamMode::Output]);
        }
    }
    let async_emitter = stream::resolve_background_async_event_emitter(ctx);
    if let Some(emitter) = event_emitter {
        emitter.model_call_start();
    }
    if let Some(emitter) = &async_emitter {
        emitter.model_call_start();
    }
    let mut chunk_index_ref: u32 = 0;
    // Mirrors java `ReactModelInvoke.invokeModelBody`: real `model.stream`
    // when llmStreaming, else one synthesized chunk from `model.invoke`.
    let mut stream: Pin<Box<dyn futures::Stream<Item = Result<AssistantMessageChunk, crate::common::exception::BaseError>> + Send>> =
        if llm_streaming {
            model.stream(&config.model_name, &messages, tool_list)
        } else {
            let message = model.invoke(&config.model_name, &messages, tool_list).await?;
            let single = to_single_chunk(&message);
            Box::pin(futures::stream::iter(vec![
                Ok::<_, crate::common::exception::BaseError>(single),
            ]))
        };
    let mut merged_chunk: Option<AssistantMessageChunk> = None;
    while let Some(chunk_result) = stream.next().await {
        // Java's stream is a lazy iterator: a mid-stream error throws out of
        // `next()`, failing the whole model call (ON_MODEL_EXCEPTION) even
        // when chunks were already merged — fail-fast here too, skipping
        // `model_call_end` exactly like the thrown path does.
        let chunk = match chunk_result {
            Ok(c) => c,
            Err(e) => {
                log::error!(
                    target: "openjiuwen.llm",
                    "LLM stream chunk error, model_name={}, error={}",
                    config.model_name,
                    e
                );
                return Err(e);
            }
        };
        match merged_chunk.as_mut() {
            Some(merged) => merged.add(&chunk),
            None => merged_chunk = Some(chunk.clone()),
        }
        if let Some(target) = delivery.as_deref_mut() {
            target.push(&chunk);
        } else {
            stream::write_stream_chunk(
                session,
                &mut chunk_index_ref,
                &chunk,
                event_emitter.as_deref(),
                async_emitter.as_deref(),
                stream_tracker,
            );
        }
    }
    let final_chunk = merged_chunk.unwrap_or_else(AssistantMessageChunk::empty);
    let usage_map = stream::build_usage_payload(Some(&final_chunk));
    let usage_map = match usage_map {
        Value::Object(m) => m,
        other => {
            let mut m = Map::new();
            m.insert("usage_metadata".to_string(), other);
            m
        }
    };
    if let Some(emitter) = event_emitter {
        emitter.model_call_end(usage_map.clone());
    }
    if let Some(emitter) = &async_emitter {
        emitter.model_call_end(usage_map.clone());
    }
    Ok(AssistantMessage {
        content: match &final_chunk.content {
            Some(s) => Value::String(s.clone()),
            None => Value::Null,
        },
        tool_calls: final_chunk.tool_calls.clone(),
        usage_metadata: final_chunk.usage_metadata.clone(),
        finish_reason: final_chunk.finish_reason.clone(),
        reasoning_content: final_chunk.reasoning_content.clone(),
        ..AssistantMessage::new("")
    })
}

/// Publish the live transcript so a JNI rail sees a non-null `ctx.getContext()`.
pub(crate) fn publish_rail_context(model_context: &ModelContext) {
    let json = serde_json::to_string(model_context.get_messages()).unwrap_or_default();
    rrc::set_rail_context_messages(&json);
}

/// Apply a JNI rail's transcript mutation onto the live context, then clear.
pub(crate) fn apply_rail_context(model_context: &mut ModelContext) {
    if let Some(messages) = crate::agent_base::rail_writeback::take_context_messages() {
        match serde_json::from_value::<Vec<BaseMessage>>(messages) {
            Ok(updated) => {
                log::info!(
                    "[RAIL-CONTEXT] transcript writeback applied: {} -> {} messages",
                    model_context.get_messages().len(),
                    updated.len(),
                );
                model_context.set_messages(updated);
            }
            Err(e) => log::warn!("[RAIL-CONTEXT] transcript writeback parse failed: {}", e),
        }
    }
    rrc::set_rail_context_messages("");
}

#[cfg(test)]
mod tests_moved {
    use super::*;
    use crate::duplexagent::react::react_loop::ReactLoop;
    use crate::duplexagent::schema::react_round_context as rrc;
    use crate::models::chunk::AssistantMessageChunk;
    use crate::models::message::{AssistantMessage, BaseMessage, ToolMessage};
    use crate::models::tool_call::ToolCall;
    use crate::models::usage::UsageMetadata;
    use crate::session::agent_session::AgentSessionApi;
    use ::serde_json::Value;

    /// Build a `BaseMessage` literal for tests (all roles are one struct).
    fn msg(role: &str, content: &str) -> crate::models::message::BaseMessage {
        crate::models::message::BaseMessage {
            role: role.to_string(),
            content: Value::String(content.to_string()),
            name: None,
            tool_call_id: None,
            tool_calls: None,
            reasoning_content: None,
            metadata: None,
        }
    }

    #[tokio::test]
    async fn publish_rail_context_exposes_live_transcript() {
        rrc::bind_task_scope(Some("task-1".to_string()), async {
            let mut model_context = ModelContext::new("sid", 10);
            model_context.set_messages(vec![msg("user", "导航去陆家嘴")]);
            self::publish_rail_context(&model_context);

            let published = rrc::current_rail_context_messages().expect("snapshot published");
            let parsed: Vec<BaseMessage> = serde_json::from_str(&published).expect("valid json");
            assert_eq!(parsed.len(), 1);
            assert_eq!(parsed[0].role, "user");
        })
        .await;
    }

    /// `DemoNaviInputRequiredUtil.persistInputRequiredTranscript` appends the
    /// close-assistant through `ctx.getContext().addMessages(...)`. That write
    /// lands on the Java-side snapshot, so it only survives if the writeback is
    /// applied back onto the live rust context.
    #[tokio::test]
    async fn apply_rail_context_writes_rail_mutation_back() {
        rrc::bind_task_scope(Some("task-1".to_string()), async {
            let mut model_context = ModelContext::new("sid", 10);
            model_context.set_messages(vec![msg("user", "导航去陆家嘴")]);
            self::publish_rail_context(&model_context);

            // Java rail appended an assistant message to its RailModelContext.
            let mutated = serde_json::to_value(vec![
                msg("user", "导航去陆家嘴"),
                msg("assistant", "（已向 SA 询问 POI 序号，等待用户选择。）"),
            ])
            .unwrap();
            crate::agent_base::rail_writeback::stash_context_messages(mutated);

            self::apply_rail_context(&mut model_context);

            assert_eq!(model_context.get_messages().len(), 2);
            assert_eq!(model_context.get_messages()[1].role, "assistant");
            // Snapshot cleared so the next fire cannot reuse a stale transcript.
            assert!(rrc::current_rail_context_messages().is_none());
        })
        .await;
    }

    /// No rail wrote -> nothing comes back -> the live context is untouched.
    #[tokio::test]
    async fn apply_rail_context_without_writeback_is_noop() {
        rrc::bind_task_scope(Some("task-1".to_string()), async {
            let mut model_context = ModelContext::new("sid", 10);
            model_context.set_messages(vec![msg("user", "导航去陆家嘴")]);
            self::publish_rail_context(&model_context);

            self::apply_rail_context(&mut model_context);

            assert_eq!(model_context.get_messages().len(), 1);
        })
        .await;
    }

    #[test]
    fn stamp_model_call_iteration_writes_llm_iteration() {
        let mut ctx = AgentCallbackContext::new();
        super::super::super::reactloop::react_model_invoke::stamp_model_call_iteration(&mut ctx, 3);
        assert_eq!(ctx.extra.get("llm_iteration").unwrap(), 3);
    }

    #[test]
    fn log_llm_output_smoke() {
        let asst = msg("assistant", "hello world");
        super::super::super::reactloop::react_model_invoke::log_llm_output(
            None,
            1,
            false,
            &asst,
            &[],
            None,
        );
        let ctx = AgentCallbackContext::new();
        super::super::super::reactloop::react_model_invoke::log_llm_output(
            None,
            1,
            true,
            &asst,
            &[],
            Some(&ctx),
        );
    }
}
