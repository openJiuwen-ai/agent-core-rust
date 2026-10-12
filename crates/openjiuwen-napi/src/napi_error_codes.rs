//! FFI **boundary** error codes — the single home for every B-class code the
//! napi surface emits.
//!
//! # Two error classes (spec《openjiuwen-napi 接口规范》§7)
//!
//! * **A 类「核心域错误」** —— core 返回 `Err(BaseError)`，经 `napi_result_or_error`
//!   透传 `BaseError::to_dict()`，号 = core `common/exception.rs` 的 `to_code()`
//!   映射。**本模块不定义 A 类号，FFI 也不得重编。**
//! * **B 类「FFI 边界错误」** —— FFI 自身条件失败（句柄不存在 / 入参 JSON 非法 /
//!   引擎未创建 / env 失败），core 无对位。**本文所有常量都是 B 类**，与 jni 共用
//!   同一份号表。
//!
//! # 号段（spec §7.3）
//!
//! | 号段 | 域 | 状态 |
//! |---|---|---|
//! | `120100` | agent 句柄不存在 | 冻结（jni 既有，26+ 处） |
//! | `120101`–`120102` | duplexagent 专用 | 冻结（jni 既有；napi 自 **B03** 起在用） |
//! | `120103` | agent 入参（skill path 非法） | B10 新增（napi 独有） |
//! | `120200` | —— A 类占用（`AgentToolNotFound`）⇒ **B 类禁占** | 禁占 |
//! | `120300`–`120303` | context 引擎（引擎/上下文/序列化/JSON） | 冻结（jni + napi 一致） |
//! | `120400`–`120499` | a2a（client + server） | 已用 `120400` / `120401` / `120403` / `120404` |
//! | `120500`–`120599` | duplexAgent | 已用 `120500` / `120501`（B03）/ `120502`（B04） |
//! | `120600`–`120699` | multiAgent | 已用 `120600`–`120603`（B07） |
//! | `120700`–`120799` | workflow | 已用 `120700` / `120701` / `120702`（B05）；`120703` 预留（busy） |
//! | `120800`–`120899` | memory | 已用 `120800` / `120801`（B08） |
//! | `120900`–`120999` | checkpoint / kv（store） | 已用 `120900` / `120901` / `120902` / `120903`（B06） |
//! | `121000`–`121099` | session | 已用 `121000` / `121001`（B09） |
//! | `121100`–`121199` | model / mcp / tool | 已用 `121100`（`ERR_MCP_HANDLE`）/ `121101`（`ERR_TOOL_PAYLOAD`，B09） |
//! | `121200`–`121299` | plugin / remoteAgentAccess | 已用 `121200` / `121201`（plugin，B11）/ `121202`（`ERR_REMOTE_AGENT_HANDLE`，B11） |
//! | `121300`–`121399` | common / runner | 已用 `121300`（`ERR_RUNNER_RESOURCE`，B09） |
//!
//! # B01 note — the one renumber
//!
//! `napi_mcp.rs` previously carried its own `ERR_HANDLE = 120100`, which
//! **collided** with 「agent 句柄不存在」(same number, different semantics;
//! jni uses `120100` for agent-not-found only). B01 moved it here as
//! [`ERR_MCP_HANDLE`] = `121100` (the model/mcp/tool segment). All B-class
//! codes now live in this one module so a future collision is a compile error
//! rather than a silent alias (spec §7.4).

/// B-class: the agent id has no live entry in the ReAct/controller registry.
///
/// **Value frozen at `120100`** — matches jni exactly
/// (`crates/openjiuwen-jni/src/react_agent.rs:143`, 26+ call sites), so the two
/// bindings stay in lockstep (spec §7.3).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_AGENT_NOT_FOUND: i32 = 120100;

/// B-class: a duplex-agent call was missing its `sessionId` (or was passed a
/// blank one).
///
/// **Value frozen at `120101`** — the jni condition is identical
/// (`crates/openjiuwen-jni/src/duplex_react_agent.rs`, "sessionId is required"),
/// so the number is shared rather than re-minted (spec §7.3).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_DUPLEX_SESSION_ID: i32 = 120101;

/// B-class: a duplex-agent call had a missing / invalid payload — a required
/// argument was absent, or a JSON argument could not be used.
///
/// **Value frozen at `120102`** — matches jni
/// (`crates/openjiuwen-jni/src/duplex_react_agent.rs`, invalid/missing payload).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_DUPLEX_PAYLOAD: i32 = 120102;

/// B-class: an `agent` argument was missing or unusable — the `skillPathJson`
/// passed to `agentRegisterSkill` was not a non-empty JSON string or an array
/// of non-empty strings (the shapes core's `SkillUtil::register_skills`
/// accepts). napi-originated (B10); jni has no agent-skill face. Minted into
/// the agent band rather than reusing the context-segment `ERR_INVALID_JSON`,
/// so a host can tell which domain rejected the argument.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_AGENT_PAYLOAD: i32 = 120103;

/// B-class: a context-engine handle has no live entry.
/// Frozen — matches jni `jni_context_engine.rs:164`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_ENGINE_NOT_FOUND: i32 = 120300;

/// B-class: a `Context` object has no live entry for (contextId, sessionId).
/// Frozen — matches jni `jni_context_engine.rs:261`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_CONTEXT_NOT_FOUND: i32 = 120301;

/// B-class: serializing a core value to JSON failed.
/// Frozen — matches jni `jni_context_engine.rs:268`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_SERIALIZE: i32 = 120302;

/// B-class: an argument JSON string failed to parse.
/// Frozen — matches jni `jni_context_engine.rs:283`.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_INVALID_JSON: i32 = 120303;

/// B-class: an a2a call failed (transport / protocol / timeout).
/// napi-originated (jni has no a2a boundary codes).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_A2A: i32 = 120400;

/// B-class: creating the a2a client failed (env / config).
/// napi-originated. Consumed since **B02** by the a2a server face — wrapping a
/// host callback in a threadsafe function failed
/// (`a2aServerRegisterHandler` / `a2aServerHandleRequest`).
#[allow(dead_code)]
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_A2A_ENV: i32 = 120401;

/// B-class: starting an a2a server failed — a bad card / config / address, or a
/// missing required argument (`a2aServerStart`, `a2aServerRegisterHandler`).
/// napi-originated.
#[allow(dead_code)]
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_A2A_SERVER_START: i32 = 120403;

/// B-class: building the a2a task store failed (bad / unreachable redis url).
/// napi-originated (`a2aServerSetTaskStoreRedis`).
#[allow(dead_code)]
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_A2A_TASK_STORE: i32 = 120404;

/// B-class: constructing a duplex agent failed — a bad card / runtime config /
/// context-engine config, or the async `DuplexReActAgent::new` returned a core
/// error and there was no agent id to hand back (`duplexAgentCreate`).
/// napi-originated (jni logs the same condition but keeps no code for it).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_DUPLEX_CREATE: i32 = 120500;

/// B-class: a duplex-agent stream could not be set up or ended abnormally — a
/// missing `onChunk` callback, a failed threadsafe-function creation, or an
/// error surfaced mid-drain (which also rides the terminal `stream_end` frame).
/// napi-originated (`duplexAgentStream`, `duplexAgentSetLivePushHandler`).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_DUPLEX_STREAM: i32 = 120501;

/// B-class: installing a process-level duplex-agent **host handler** failed —
/// the threadsafe function wrapping the ArkTS callback could not be created
/// (`duplexAgentSetRemoteA2aCancelHandler` / `duplexAgentSetReplyIdBindHandler`
/// / `duplexAgentSetStreamTaskBindHandler`). napi-originated (B04); jni installs
/// the same three handlers as Java statics and has no boundary code for this.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_DUPLEX_HANDLER: i32 = 120502;

/// B-class: a workflow handle has no live entry in the napi-local registry
/// (`workflowGetCard` / `workflowDestroy` / the builder faces / the two async
/// execution faces). napi-originated (B05).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_WORKFLOW_NOT_FOUND: i32 = 120700;

/// B-class: a workflow argument was missing or unusable — a bad `cardJson`, an
/// invalid `argsJson` / `sourceJson` / `inputsJson`, or a required argument
/// absent. napi-originated (B05).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_WORKFLOW_PAYLOAD: i32 = 120701;

/// B-class: a required host callback (node body / conditional router) could not
/// be installed, or a synchronous builder call arrived while the workflow held
/// the lock (a run in flight — see the module's lock discipline note).
/// napi-originated (B05).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_WORKFLOW_HANDLER: i32 = 120702;

/// B-class: a store handle (KV or checkpoint) has no live entry in the
/// napi-local registry. napi-originated (B06); the two faces share one number
/// because the condition is identical (jni keeps its handles as strings and has
/// no boundary code for it).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_STORE_HANDLE: i32 = 120900;

/// B-class: a store argument was missing, or its JSON could not be parsed / was
/// the wrong shape (`configJson` / `valueJson` / `keysJson` / `snapshotJson` /
/// `sessionId`). napi-originated (B06).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_STORE_PAYLOAD: i32 = 120901;

/// B-class: a store backend could not be constructed — an unknown/unusable
/// backend `type`, or the sqlite file could not be opened
/// (`kvConnect` / `checkpointCreate`). napi-originated (B06).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_STORE_BACKEND: i32 = 120902;

/// B-class: a store **operation** failed (`kv::StoreError` — backend IO or an
/// unsupported op). It is B-class rather than A-class because `StoreError` is
/// **not** a `BaseError`: it carries no core `to_code()` number to pass through,
/// and A-class numbers must never be minted by the FFI (spec §7.1). Hence the
/// store segment (spec §7.3). napi-originated (B06).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_STORE_OPERATION: i32 = 120903;

/// B-class: a multi-agent team handle has no live entry in the napi-local
/// registry. napi-originated (B07).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_MULTI_AGENT_HANDLE: i32 = 120600;

/// B-class: a multi-agent argument was missing, or its JSON could not be parsed
/// / was the wrong shape (`configJson` / `providerJson` / `messageJson`, or a
/// required positional argument absent). napi-originated (B07).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_MULTI_AGENT_PAYLOAD: i32 = 120601;

/// B-class: a synchronous team mutation (add / remove member, configure)
/// arrived while a run held the team lock — rejected rather than queued (B05's
/// lock discipline: never block the ArkTS main thread on a lock a host callback
/// may be waiting behind). napi-originated (B07).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_MULTI_AGENT_BUSY: i32 = 120602;

/// B-class: a multi-agent team or member could not be built at the FFI
/// boundary — the threadsafe function wrapping a host callback could not be
/// created (`multiAgentInvokeAsync` / `multiAgentStream` / `multiAgentSendAsync`),
/// or the config had no usable kind. Core-side build failures (missing global
/// registry, `SupervisorAgent::create` error) are A-class and pass through
/// unchanged. napi-originated (B07).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_MULTI_AGENT_CREATE: i32 = 120603;

/// B-class: a memory provider handle has no live entry in the napi-local
/// registry. napi-originated (B08); the mem0 face is the only reachable one, so
/// the whole memory segment currently serves that single provider.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_MEMORY_HANDLE: i32 = 120800;

/// B-class: a memory argument was missing, or its JSON could not be parsed /
/// was the wrong shape (`contextJson` / `argsJson` / `messagesJson`, or a
/// required positional argument absent). napi-originated (B08).
///
/// **There is no `CREATE` code in this segment, on purpose**: building a mem0
/// provider is infallible (`Mem0MemoryProvider::new` is a plain constructor) and
/// a missing API key is core's own A-class `MemorySetConfigExecutionError`
/// (158007), which passes through unchanged. Only these two conditions are
/// minted at the boundary.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_MEMORY_PAYLOAD: i32 = 120801;

/// B-class: an MCP client handle has no live entry.
///
/// **Was `120100` before B01** — that collided with [`ERR_AGENT_NOT_FOUND`].
/// Moved into the model/mcp/tool segment (spec §7.4); the HAR had never been
/// distributed, so the change costs nothing.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_MCP_HANDLE: i32 = 121100;

/// B-class: a `session` call named a `sessionId` that no live duplex session
/// answers to — the id is unknown, or its agent has already released the
/// session (`sessionWriteStream` / `sessionGetEnv` / `sessionGetState` /
/// `sessionUpdateState`). napi-originated (B09); jni logs the same condition
/// ("no live duplex session for sessionId=…") and keeps no code for it.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_SESSION_HANDLE: i32 = 121000;

/// B-class: a `session` argument was missing or unusable — an empty
/// `sessionId` / `key`, a `dataJson` that is not an `OutputSchema` object, or a
/// `stateJson` that is not a non-empty object (`sessionWriteStream` /
/// `sessionGetEnv` / `sessionGetState` / `sessionUpdateState`).
///
/// `sessionMarkSuperseded` has **no** payload error on purpose: it synthesizes
/// an id-carrying `AgentSessionApi` itself, so it is a total function that
/// returns `void` (mirrors jni `native_mark_superseded`). napi-originated (B09).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_SESSION_PAYLOAD: i32 = 121001;

/// B-class: a `tool` argument was missing or unusable — a `cardJson` that does
/// not map onto a `ToolCard`, or a `toolMapJson` that is not valid JSON
/// (`toolParseCard` / `toolBuildOpenaiTool` / `toolGetTaskSupport`).
/// napi-originated (B09). Shares the model/mcp/tool segment with
/// [`ERR_MCP_HANDLE`] — the two never collide because `tool*` and `mcp*` faces
/// have disjoint argument shapes.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_TOOL_PAYLOAD: i32 = 121101;

/// B-class: a `runner` resource call named an unknown resource `kind`
/// (`runnerGetResource` / `runnerRemoveResource` — the vocabulary is
/// `tool` / `model` / `agent` / `prompt` / `agentGroup` / `sysOperation`).
/// A missing **id** is not an error: it reports `found:false` / `removed:false`,
/// the same idempotence `controllerDestroy` has. napi-originated (B09).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_RUNNER_RESOURCE: i32 = 121300;

/// B-class: a `plugin` handle has no live entry, or a `plugin` argument was
/// unusable — an unknown manager/instance handle, a `pathsJson` that is not a
/// JSON array of strings, or a `slotsJson` that is not a `{slot: alias}` map
/// (`pluginLoadSlots` / `pluginGetExternalLibrary` / `pluginCreateInstance` /
/// `pluginInitializeInstance` / `pluginCompact` / `pluginAssemble` /
/// `pluginSearchTool`). napi-originated (B11) — jni loads its `.so` from the
/// OHOS app layer and has no plugin natives.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_PLUGIN_HANDLE: i32 = 121200;

/// B-class: a `plugin` **call** failed inside core — the plugin's `init` /
/// `compact` / `assemble` / `tool_search` returned a `PluginError`, or the
/// instance has the wrong kind for the requested call (a context-engine call on
/// a tool-search plugin, or vice versa). Distinct from [`ERR_PLUGIN_HANDLE`]
/// (bad handle / bad argument) so the host can tell "wrong call" from "no such
/// plugin". napi-originated (B11).
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_PLUGIN_CALL: i32 = 121201;

/// B-class: a `remoteAgentAccess` handle has no live entry, or a
/// `remoteAgentAccessCreate` / invoke argument was unusable — an empty / invalid
/// `clientConfigJson`, an `inputsJson` that is not a JSON object, or a streaming
/// call without an `onFrame` (`remoteAgentAccessInvoke` /
/// `remoteAgentAccessInvokeStreaming` / `remoteAgentAccessCancel` /
/// `remoteAgentAccessStop` / `remoteAgentAccessDestroy`). napi-originated (B11);
/// jni's `nativeCreate` carries no boundary code for this.
#[cfg_attr(not(target_env = "ohos"), allow(dead_code))]
pub const ERR_REMOTE_AGENT_HANDLE: i32 = 121202;

#[cfg(test)]
mod tests {
    use super::*;

    /// The B-class codes must stay in their assigned segments (spec §7.3) and
    /// must never alias each other — the pre-B01 `120100` collision is exactly
    /// what this guards against.
    #[test]
    fn boundary_codes_are_unique_and_in_their_segments() {
        let all = [
            ERR_AGENT_NOT_FOUND,
            ERR_DUPLEX_SESSION_ID,
            ERR_DUPLEX_PAYLOAD,
            ERR_AGENT_PAYLOAD,
            ERR_ENGINE_NOT_FOUND,
            ERR_CONTEXT_NOT_FOUND,
            ERR_SERIALIZE,
            ERR_INVALID_JSON,
            ERR_A2A,
            ERR_A2A_ENV,
            ERR_A2A_SERVER_START,
            ERR_A2A_TASK_STORE,
            ERR_DUPLEX_CREATE,
            ERR_DUPLEX_STREAM,
            ERR_DUPLEX_HANDLER,
            ERR_WORKFLOW_NOT_FOUND,
            ERR_WORKFLOW_PAYLOAD,
            ERR_WORKFLOW_HANDLER,
            ERR_STORE_HANDLE,
            ERR_STORE_PAYLOAD,
            ERR_STORE_BACKEND,
            ERR_STORE_OPERATION,
            ERR_MULTI_AGENT_HANDLE,
            ERR_MULTI_AGENT_PAYLOAD,
            ERR_MULTI_AGENT_BUSY,
            ERR_MULTI_AGENT_CREATE,
            ERR_MEMORY_HANDLE,
            ERR_MEMORY_PAYLOAD,
            ERR_MCP_HANDLE,
            ERR_SESSION_HANDLE,
            ERR_SESSION_PAYLOAD,
            ERR_TOOL_PAYLOAD,
            ERR_RUNNER_RESOURCE,
            ERR_PLUGIN_HANDLE,
            ERR_PLUGIN_CALL,
            ERR_REMOTE_AGENT_HANDLE,
        ];
        let mut sorted = all.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), all.len(), "B-class codes must be unique");

        assert_eq!(ERR_AGENT_NOT_FOUND, 120100);
        assert_eq!(ERR_DUPLEX_SESSION_ID, 120101);
        assert_eq!(ERR_DUPLEX_PAYLOAD, 120102);
        assert_eq!(ERR_AGENT_PAYLOAD, 120103);
        assert!((120300..120400).contains(&ERR_ENGINE_NOT_FOUND));
        assert!((120300..120400).contains(&ERR_CONTEXT_NOT_FOUND));
        assert!((120300..120400).contains(&ERR_SERIALIZE));
        assert!((120300..120400).contains(&ERR_INVALID_JSON));
        assert!((120400..120500).contains(&ERR_A2A));
        assert!((120400..120500).contains(&ERR_A2A_ENV));
        assert!((120400..120500).contains(&ERR_A2A_SERVER_START));
        assert!((120400..120500).contains(&ERR_A2A_TASK_STORE));
        assert!((120500..120600).contains(&ERR_DUPLEX_CREATE));
        assert!((120500..120600).contains(&ERR_DUPLEX_STREAM));
        assert!((120500..120600).contains(&ERR_DUPLEX_HANDLER));
        assert!((120700..120800).contains(&ERR_WORKFLOW_NOT_FOUND));
        assert!((120700..120800).contains(&ERR_WORKFLOW_PAYLOAD));
        assert!((120700..120800).contains(&ERR_WORKFLOW_HANDLER));
        assert!((120900..121000).contains(&ERR_STORE_HANDLE));
        assert!((120900..121000).contains(&ERR_STORE_PAYLOAD));
        assert!((120900..121000).contains(&ERR_STORE_BACKEND));
        assert!((120900..121000).contains(&ERR_STORE_OPERATION));
        assert!((120600..120700).contains(&ERR_MULTI_AGENT_HANDLE));
        assert!((120600..120700).contains(&ERR_MULTI_AGENT_PAYLOAD));
        assert!((120600..120700).contains(&ERR_MULTI_AGENT_BUSY));
        assert!((120600..120700).contains(&ERR_MULTI_AGENT_CREATE));
        assert!((120800..120900).contains(&ERR_MEMORY_HANDLE));
        assert!((120800..120900).contains(&ERR_MEMORY_PAYLOAD));
        assert!((121100..121200).contains(&ERR_MCP_HANDLE));
        assert!((121000..121100).contains(&ERR_SESSION_HANDLE));
        assert!((121000..121100).contains(&ERR_SESSION_PAYLOAD));
        assert!((121100..121200).contains(&ERR_TOOL_PAYLOAD));
        assert!((121300..121400).contains(&ERR_RUNNER_RESOURCE));
        assert!((121200..121300).contains(&ERR_PLUGIN_HANDLE));
        assert!((121200..121300).contains(&ERR_PLUGIN_CALL));
        assert!((121200..121300).contains(&ERR_REMOTE_AGENT_HANDLE));
    }

    /// `120200` is A-class territory (core `AgentToolNotFound`) — a B-class
    /// code must never land there (spec §7.3 「禁占」).
    #[test]
    fn b_class_avoids_the_a_class_reserved_slot() {
        let codes = [
            ERR_AGENT_NOT_FOUND,
            ERR_DUPLEX_SESSION_ID,
            ERR_DUPLEX_PAYLOAD,
            ERR_AGENT_PAYLOAD,
            ERR_ENGINE_NOT_FOUND,
            ERR_CONTEXT_NOT_FOUND,
            ERR_SERIALIZE,
            ERR_INVALID_JSON,
            ERR_A2A,
            ERR_A2A_ENV,
            ERR_A2A_SERVER_START,
            ERR_A2A_TASK_STORE,
            ERR_DUPLEX_CREATE,
            ERR_DUPLEX_STREAM,
            ERR_DUPLEX_HANDLER,
            ERR_WORKFLOW_NOT_FOUND,
            ERR_WORKFLOW_PAYLOAD,
            ERR_WORKFLOW_HANDLER,
            ERR_STORE_HANDLE,
            ERR_STORE_PAYLOAD,
            ERR_STORE_BACKEND,
            ERR_STORE_OPERATION,
            ERR_MULTI_AGENT_HANDLE,
            ERR_MULTI_AGENT_PAYLOAD,
            ERR_MULTI_AGENT_BUSY,
            ERR_MULTI_AGENT_CREATE,
            ERR_MEMORY_HANDLE,
            ERR_MEMORY_PAYLOAD,
            ERR_MCP_HANDLE,
            ERR_SESSION_HANDLE,
            ERR_SESSION_PAYLOAD,
            ERR_TOOL_PAYLOAD,
            ERR_RUNNER_RESOURCE,
            ERR_PLUGIN_HANDLE,
            ERR_PLUGIN_CALL,
            ERR_REMOTE_AGENT_HANDLE,
        ];
        assert!(!codes.contains(&120200));
    }
}
