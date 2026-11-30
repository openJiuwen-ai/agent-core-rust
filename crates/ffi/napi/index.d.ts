// AUTHORITATIVE type declaration for the openjiuwen-napi SDK native module
// (libjiuwenrust_napi.so). This file at the crate root is the single source
// of truth for the ArkTS-facing NAPI surface; it MUST stay in lockstep with
// the methods registered via `*_property_descriptors()` in `src/*.rs` (wired
// into `module_registration::module_init`) and with the per-arg arity/return
// type of each `*_cb` (NAPI reads argv positionally and ignores extra args, so
// declared params must match the documented contract, and optional params MUST
// be declared `?` so ArkTS callers can omit them).
//
// Naming follows《openjiuwen-napi 接口规范》§2/§3: `<域前缀><动词><名词>`, all
// lowerCamelCase, where 域前缀 is the FULL core module name — never an
// abbreviation (`session*`, not `sess*`; `sysOperation*`, not `sys*`). The same
// domain prefix always sorts adjacent here, standing in for the namespace
// grouping OpenHarmony's own APIs use (spec §0.2 — NAPI's flat `.so` export
// surface has no namespace available).
//
// Three contract places must name the same set: the Rust registrations, THIS
// file, and `sdk/openjiuwen/src/main/ets/Index.ets` (which re-exports **by
// explicit name** — a name missing there is `undefined` at the app layer).
// Enforced by `tests/arch_napi_naming.rs`.
//
// Distribution: a `dist.ps1` build step cross-compiles the `.so` and stages it
// + THIS file into `sdk/` HAR project, packed as `openjiuwen.har`
// (openjiuwen/oh-package.json5 + Index.ets re-export + libs/<abi>/.so +
// cpp/types/.../index.d.ts). App developers depend on the HAR and import by
// PACKAGE name, not the raw .so:
//   import * as jiuwen from 'openjiuwen';
//   jiuwen.agentCreate('id', 'name', 'desc')
// `examples/demo_napi_hap` is a pure consumer — its `entry/oh-package.json5`
// has `"openjiuwen": "file:../../../sdk/openjiuwen/build/default/outputs/default/openjiuwen.har"`,
// and it has NO local `cpp/types` or `libs/` (both come from the HAR).
// Signatures here are the REAL contract (verified against each `*_cb`).
//
// Boundary protocol (spec §4): every method takes positional args (complex
// structures as JSON strings) and returns a JSON string — except the
// handle-returning `*Create` methods (number/string id) and the confirmation
// strings (`agentAddTool` → "added_{name}", `agentStream` → "started").
// Three return shapes, **mutually distinguishable** (spec §4.3):
//   1. success: a serialized Value (e.g. {"output":"...","result_type":"answer"})
//   2. core error: BaseError::to_dict() → {"code","status","message"}
//      — NOTE: no `result_type` key; `status` is the SCREAMING_SNAKE variant name
//   3. boundary error: {"code":number,"message":string,"result_type":"error"}
//      — has `result_type`, no `status`
// ArkTS dispatches on that asymmetry (spec §4.4), NOT on `result_type` alone.

// ---- agent (single_agent 门面 `agents`; sync ReAct surface) ----
// agentCreate(id, name, description) builds an AgentCard (card_json is a
// JSON string that can also be passed via agentConfigure after a bare create).
export function agentCreate(agentId: string, name: string, description: string): string;
export function agentConfigure(agentId: string, configJson: string): void;
export function agentInvoke(agentId: string, inputsJson: string, conversationId?: string): string;
export function agentGetCard(agentId: string): string;
export function agentDestroy(agentId: string): void;
export function agentAddTool(agentId: string, toolCardJson: string): string;

// ---- B10 agent 补面 — config read-back + tool manage/list + skill registration ----
// agentGetConfig returns the agent's full config document (agentConfigure's
// symmetry). agentListTools returns a JSON array of tool names; agentRemoveTool
// returns 1/0 (idempotent — 0 when no such tool). agentRegisterSkill takes a JSON
// path string (one) or array of strings (many); a shape core's skill registrar
// would silently ignore is a boundary payload error (120103) here.
export function agentGetConfig(agentId: string): string;
export function agentListTools(agentId: string): string;
export function agentRemoveTool(agentId: string, toolName: string): number;
export function agentRegisterSkill(agentId: string, skillPathJson: string): void;

// ---- agent (streaming, tsfn) — agentStream + agentAddCallbackTool ----
export function agentStream(
  agentId: string,
  query: string,
  conversationId: string,
  onChunk: (type: string, payload: string) => void,
): string;
export function agentAddCallbackTool(
  agentId: string,
  toolCardJson: string,
  arkTsFn: (inputsJson: string) => string | Promise<string>,
): string;

// ---- model (custom-model callback bridge) ----
export type CustomModelEventType = 'chunk' | 'completed' | 'failed' | 'cancelled';
export function modelRegisterCustom(
  clientId: string,
  submit: (requestJson: string) => void,
  cancel?: (callId: string) => void,
): string;
export function modelEmitCustomEvent(
  callId: string,
  eventType: CustomModelEventType,
  payloadJson: string,
): number;
export function modelUnregisterCustom(clientId: string): number;

// ---- sysOperation (local fs/code/shell) ----
export function sysOperationCreate(configJson: string): number;
export function sysOperationDestroy(handle: number): void;
export function sysOperationReadFile(handle: number, path: string, encoding?: string): string;
export function sysOperationWriteFile(handle: number, path: string, content: string): string;
export function sysOperationListFiles(handle: number, path: string, recursive?: boolean, maxDepth?: number): string;
export function sysOperationSearchFiles(handle: number, path: string, pattern: string): string;
export function sysOperationExecuteCode(handle: number, code: string, language: string, timeoutSeconds?: number): string;
export function sysOperationExecuteCmd(handle: number, command: string, cwd?: string, timeoutMs?: number): string;

// ---- model (LLM invoke/stream/generate + call-id) ----
export function modelCreate(clientConfigJson: string, requestConfigJson?: string): string;
export function modelInvoke(handle: string, messagesJson: string, toolsJson?: string, modelName?: string, override?: string): string;
export function modelStream(handle: string, messagesJson: string, toolsJson?: string, modelName?: string, override?: string): string;
export function modelDestroy(handle: string): void;
export function modelGenerateImage(handle: string, messagesJson: string, modelName?: string, size?: string, negativePrompt?: string, n?: string, promptExtend?: string, watermark?: string, seed?: string): string;
export function modelGenerateSpeech(handle: string, messagesJson: string, modelName?: string, voice?: string, languageType?: string): string;
export function modelGenerateVideo(handle: string, messagesJson: string, imgUrl?: string, audioUrl?: string, modelName?: string, size?: string, resolution?: string, duration?: number, promptExtend?: boolean, watermark?: boolean, negativePrompt?: string, seed?: number): string;
export function modelCallIdSet(callId: string): void;
export function modelCallIdGet(handle: string): string;
export function modelCallIdClear(handle: string): void;

// ---- M4 runner (Runner lifecycle + agent execution + tool dispatch) ----
export function runnerStart(): void;
export function runnerStop(): void;
export function runnerIsStarted(): number;
export function runnerRelease(sessionId: string): void;
export function runnerSetConfig(configJson: string): void;
export function runnerRunAgent(agentId: string, inputsJson: string, sessionId?: string): string;
export function runnerRunAgentStreaming(agentId: string, inputsJson: string, sessionId?: string): string;
export function runnerGenerateWorkflowKey(workflowId: string, workflowVersion?: string): string;
export function runnerAddCallbackTool(
  arkTsFn: (inputsJson: string) => string | Promise<string>,
  toolCardJson: string,
  tag: string,
): string;
// B09 — the read/remove side of the same process-wide registry
// `runnerAddCallbackTool` writes into. `kind` is one of `tool` / `model` /
// `agent` / `prompt` / `agentGroup` / `sysOperation`.
export function runnerListResources(): string;
export function runnerGetResource(kind: string, id: string): string;
export function runnerRemoveResource(kind: string, id: string): string;

// ---- B10 runner 补面 — the runnerSetConfig read-back ----
// Returns the effective global RunnerConfig JSON (the process defaults before
// any runnerSetConfig, so a host can diff what it set against what is live).
export function runnerGetConfig(): string;

// ---- B10 common — the one process-level base face ----
// commonSetLogLevel sets the process-wide max log level from a numeric level
// (core bands: >=50 Error / >=40 Warn / >=20 Info / else Debug). Any integer is
// legal, so the call is total (never a boundary error).
export function commonSetLogLevel(level: number): void;

// ---- M4 mcp (MCP client) ----
export function mcpCreate(configJson: string): number;
export function mcpConnect(handle: number, retry?: number, timeout?: number): number;
export function mcpDisconnect(handle: number, timeout?: number): number;
export function mcpListTools(handle: number, timeoutSeconds?: number): string;
export function mcpCallTool(handle: number, toolName: string, argsJson?: string, timeoutSeconds?: number): string;
export function mcpSendCustomRequest(handle: number, method: string, paramsJson?: string, timeoutSeconds?: number): string;
export function mcpDestroy(handle: number): void;
// One-shot: connect an MCP client + register all its tools onto a ReAct agent
// so the LLM can call them. Returns JSON {server_id, attached:[{name,description}]}.
export function mcpAttachToAgent(handle: number, agentId: string, retry?: number, timeout?: number): string;
export function mcpAttachToAgentAsync(handle: number, agentId: string, retry?: number, timeout?: number, onDone: (summaryJson: string) => void): string;

// ---- controller ----
export function controllerCreate(id: string, name: string, description: string, configJson?: string): string;
export function controllerInvoke(agentId: string, inputsJson: string, conversationId?: string): string;
export function controllerStream(agentId: string, inputsJson: string, conversationId?: string): string;
export function controllerGetCard(agentId: string): string;
export function controllerDestroy(agentId: string): void;
// B09 — the answer reducer `runnerRunAgent` applies internally, exposed so a
// host holding a raw `ControllerOutput` (from `controllerInvoke`) or a raw
// chunk (an element of `controllerStream`'s array) can reduce it identically.
export function controllerExtractAnswer(outputJson: string): string;
export function controllerExtractChunkAnswer(chunkJson: string): string;

// ---- context (engine handle + context objects) ----
export function contextEngineCreate(configJson: string): string;
export function contextEngineDispose(handle: string): void;
export function contextCreate(
  handle: string,
  contextId: string,
  sessionId: string,
  processorsJson?: string,
  historyJson?: string,
  tokenCounterJson?: string,
): string;
export function contextGet(handle: string, contextId: string, sessionId: string): string;
export function contextSave(handle: string, sessionId: string, contextIdsJson: string): void;
export function contextSize(handle: string): number;
export function contextGetMessages(handle: string): string;
export function contextAddMessages(handle: string, messagesJson: string): string;
export function contextSetMessages(handle: string, messagesJson: string): void;
export function contextPopMessages(handle: string, size: number, withHistory: boolean): string;
export function contextClearMessages(handle: string): void;
export function contextSessionId(handle: string): string;
export function contextId(handle: string): string;
export function contextStatistic(handle: string): string;
export function contextGetWindow(
  handle: string,
  systemMsgsJson?: string,
  toolsJson?: string,
  windowSizeJson?: string,
  dialogueRoundJson?: string,
  kwargsJson?: string,
): string;
export function contextCompress(handle: string, processorTypesJson?: string, kwargsJson?: string): string;

// ---- B10 context 补面 — 进程级处理器表查询 ----
// contextHasProcessor reports (1/0) whether a ContextProcessor is registered
// under `processorType`. Not handle-scoped — the registry is global, mirroring
// register_processor's install point. (Registration stays C-class: it needs a
// host-supplied Rust closure factory, which cannot cross NAPI.)
export function contextHasProcessor(processorType: string): number;

// ---- M4 a2a client (pull-mode streaming — the one sanctioned poll exception) ----
export function a2aCreate(configJson: string): number;
export function a2aDestroy(handle: number): void;
export function a2aSendMessage(handle: number, requestJson: string, timeout?: number): string;
export function a2aGetTask(handle: number, taskId: string, timeout?: number): string;
export function a2aCancelTask(handle: number, taskId: string, timeout?: number): string;
export function a2aSendStreamingStart(handle: number, requestJson: string, timeout?: number): number;
export function a2aPollEvent(streamHandle: number, timeoutMs?: number): string | null;
export function a2aSendStreamingStop(streamHandle: number): void;
export function a2aFetchAgentCard(baseUrl: string, path?: string, authHeadersJson?: string, timeoutSecs?: number): string;
export function a2aMergeEvents(eventsJson: string): string;
export function a2aFromA2aResponse(responseJson: string): string;
export function a2aResolveServiceBaseUrl(cardJson: string): string;
export function a2aNormalizeJsonRpcUrl(url: string): string;
export function a2aFromAgentCard(cardJson: string): string;
export function a2aBuildSendMessageRequest(inputsJson: string): string;
export function a2aFromA2aMessage(messageJson: string): string;
export function a2aExtractTextFromParts(valueJson: string): string;
export function a2aAppendJsonRpcPath(baseUrl: string): string;

// ---- B02 a2a server — run an A2A endpoint from ArkTS ----
//
// Two paths. (1) axum: `a2aServerStart` binds a real TCP listener; the agent
// behind it is either the core registry (by `configJson.agentId`) or the ArkTS
// callbacks from `a2aServerRegisterHandler`. (2) transport: the host owns HTTP
// and dispatches one JSON-RPC body at a time through `a2aServerHandleRequest`
// against a cached handler (`a2aServerRegisterExecutor` /
// `a2aServerSetTaskStoreInMemory|Redis`).
//
// Streaming pushes only — there is no server-side poll (the client's
// `a2aPollEvent` remains the sole poll exception). Rust → ArkTS frames arrive on
// the `onEvent(type, payloadJson)` callback (`"a2a_event"` per response, then
// `"stream_end"`); ArkTS → Rust frames are pushed with
// `a2aServerEmitStreamFrame(sinkHandle, …)` and closed with
// `a2aServerEmitStreamEnd(sinkHandle[, errorMessage])`, where `sinkHandle` is the
// third argument of the registered `streamFn`.
//
// Handler shapes: `invokeFn(inputsJson, contextJson) -> resultJson`, where
// `inputsJson` is `{query, conversation_id, message}` and `contextJson` is
// `{taskId, sessionId, metadata, httpHeaders}` (the same shape
// `a2aServerBuildRequestContext` builds). `resultJson` is an AgentResult:
// `{"status": "completed", "artifacts": [{"artifactId": …, "parts": [{"text": …}]}]}`.
// `status` alone is read (`completed` / `failed` / `canceled` / `input-required` /
// `submitted` / `working` / `rejected` / `auth-required`; unknown → the task is
// still settled, see below). Each text artifact becomes one artifact update; a
// terminal status also settles the task with the first text as the reply. If the
// handler produces no terminal status, the library appends a `completed` task so
// the A2A client is never left waiting.
export function a2aServerStart(agentCardJson: string, configJson?: string): number;
export function a2aServerStop(handle: number): void;
export function a2aServerIsRunning(handle: number): number;
export function a2aServerRegisterHandler(
  agentId: string,
  invokeFn: (inputsJson: string, contextJson: string) => string,
  streamFn?: (inputsJson: string, contextJson: string, sinkHandle: number) => void,
): string;
export function a2aServerUnregisterHandler(agentId: string): void;
export function a2aServerEmitStreamFrame(sinkHandle: number, frameJson: string): void;
export function a2aServerEmitStreamEnd(sinkHandle: number, errorMessage?: string): void;
export function a2aServerRegisterExecutor(agentId: string): string;
export function a2aServerSetTaskStoreInMemory(agentId: string): string;
export function a2aServerSetTaskStoreRedis(agentId: string, redisUrl: string): string;
export function a2aServerHandleRequest(
  agentId: string,
  body: string,
  headersJson?: string,
  onEvent?: (type: string, payloadJson: string) => void,
): string;
export function a2aServerCancelTaskExecution(taskId: string): number;
export function a2aServerBuildJsonRpcCard(inputsJson: string): string;
export function a2aServerBuildRequestContext(taskId: string, sessionId?: string, metadataJson?: string, headersJson?: string): string;
export function a2aServerConvertMessage(messageJson: string, taskId?: string, contextId?: string): string;

// ---------------------------------------------------------------------------
// B03 — duplexagent 基座 (`duplexAgent*`)
//
// The duplex agent is the bidirectional (full-duplex) ReAct agent: a normal
// agent plus a controller-side event queue, so an agent turn can be driven by
// live events (barge-in, remote A2A deltas) rather than one request/response.
// This block is the *base* half — create / drive / stream / destroy. The
// interaction faces (matcher, barge-cancel, deferred settle, remote cancel,
// rail write-back) are B04.
//
// Registry: these agents live in CORE's `duplexagent::agent_registry`, the same
// table `a2aServerStart({agentId})` resolves through — so a `duplexAgentCreate`
// followed by `a2aServerStart` serves the ArkTS-created duplex agent with no
// extra wiring (and `duplexAgentDestroy` removes it from both).
//
// Return shapes (spec §4): errors are the two documented JSON dicts — core
// domain errors (`{code,status,message}`) and boundary errors
// (`{code,message,result_type:"error"}`).
//   duplexAgentCreate          → the agent id (raw string)
//   duplexAgentGetConfig       → the ReactRuntimeConfig JSON
//   duplexAgentGetCard         → `{"id","name","description"}` ({} if unknown)
//   duplexAgentList            → an array of those card objects
//   duplexAgentConfigure       → `{"configured":true}`
//   duplexAgentAddTool         → `{"added":"<toolName>"}`
//   duplexAgentInvoke          → `{"output":…,"result_type":"answer"}` (reduced,
//                                like `agentInvoke` — not the raw ControllerOutput
//                                that `controllerInvoke` returns)
//   duplexAgentReleaseSession  → void
//   duplexAgentDestroy         → void (idempotent)
//
// `duplexAgentStream(agentId, inputsJson, conversationId?, onChunk)` is form A
// (spec §6.2/§6.3) like `agentStream`: it returns `{"result_type":"started"}`
// immediately and then calls `onChunk(type, payloadJson)` on the ArkTS main
// thread — one frame per controller chunk (`type` = that chunk's own type), then
// a terminal `onChunk("stream_end", "{}")` (or, on failure,
// `onChunk("stream_end", {"code","message","result_type":"error"})`, readable by
// the normal §4.4 dispatch). Omit `conversationId` and pass `onChunk` third.
//
// Process-level stream bridge — the four host-facing faces of
// `duplexagent::remote_a2a_stream_bridge`, a process-scoped slot table that the
// React tool-invoke site binds per `toolCallId`:
//   duplexAgentSetLivePushHandler(cb?) — install the SSE-style delta sink
//       `cb(sessionId, toolCallId, toolName, delta, displayStyle?)`; call with no
//       argument (or null) to clear it.
//   duplexAgentHasEmitter()           — 1 while a handler is installed, else 0.
//   duplexAgentForwardHostEvent(eventJson, toolName) — push one host-shaped A2A
//       event into that tool's bound column (non-object / null → ignored).
//   duplexAgentFlushFinalOutput(resultJson, toolName) — emit the merged final
//       output/response that did not already stream as deltas.
// Both push faces return void: a miss (no column bound) is logged, not signalled.
// ---------------------------------------------------------------------------
export function duplexAgentCreate(agentId: string, name: string, description: string, configJson?: string): string;
export function duplexAgentConfigure(agentId: string, configJson: string): string;
export function duplexAgentGetConfig(agentId: string): string;
export function duplexAgentGetCard(agentId: string): string;
export function duplexAgentAddTool(agentId: string, toolCardJson: string): string;
export function duplexAgentInvoke(agentId: string, inputsJson: string, conversationId?: string): string;
export function duplexAgentStream(
  agentId: string,
  inputsJson: string,
  conversationId?: string,
  onChunk: (type: string, payloadJson: string) => void,
): string;
export function duplexAgentReleaseSession(agentId: string, sessionId: string): void;
export function duplexAgentList(): string;
export function duplexAgentDestroy(agentId: string): void;
export function duplexAgentHasEmitter(): number;
export function duplexAgentSetLivePushHandler(
  callback?: (sessionId: string, toolCallId: string, toolName: string, delta: string, displayStyle?: string) => boolean,
): void;
export function duplexAgentForwardHostEvent(eventJson: string, toolName: string): void;
export function duplexAgentFlushFinalOutput(resultJson: string, toolName: string): void;

// B04 — duplexagent 交互面：门控工具登记表（15）/ 延迟结算（2）/ 进程级宿主 handler（3）
// / 工具暴露策略（1）/ MCP 异步任务（4）。
// ---------------------------------------------------------------------------
export function duplexAgentSetGatedReleaseTimeoutMs(ms: number): void;
export function duplexAgentParkGatedToolCall(sessionId: string, callJson: string): void;
export function duplexAgentApproveGatedToolCall(sessionId: string, callId: string): void;
export function duplexAgentMarkGatedToolCallBackground(sessionId: string, callId: string): void;
export function duplexAgentCompleteGatedToolCall(sessionId: string, callId: string): void;
export function duplexAgentGetGatedToolCall(sessionId: string, callId: string): string;
export function duplexAgentListResumableGatedToolCalls(sessionId: string): string;
export function duplexAgentIsGatedToolCall(sessionId: string, callId: string): number;
export function duplexAgentIsGatedToolCallWaiting(sessionId: string, callId: string): number;
export function duplexAgentIsGatedToolCallApproved(sessionId: string, callId: string): number;
export function duplexAgentCanExecuteGatedToolCall(sessionId: string, callId: string): number;
export function duplexAgentHasGatedWaitingForHost(sessionId: string, hostTaskId: string): number;
export function duplexAgentListGatedWaitingForHost(sessionId: string, hostTaskId: string): string;
export function duplexAgentListGatedApprovedForHost(sessionId: string, hostTaskId: string): string;
export function duplexAgentClearGatedSession(sessionId: string): void;
export function duplexAgentSetDeferredHandoffTimeoutSeconds(seconds: number): void;
export function duplexAgentGetDeferredHandoffTimeoutSeconds(): number;
export function duplexAgentSetRemoteA2aCancelHandler(
  callback?: (remoteAgentId: string, a2aTaskId: string) => void,
): void;
export function duplexAgentSetReplyIdBindHandler(
  callback?: (replyId: string, reactTaskId?: string) => void,
): void;
export function duplexAgentSetStreamTaskBindHandler(
  callback?: (streamTaskId: string) => void,
): void;
export function duplexAgentResolveToolExposurePolicy(policyJson: string): string;
export function duplexAgentCancelAsyncTask(mcpTaskId: string): number;
export function duplexAgentResolveAsyncTaskProgress(mcpTaskId: string): string;
export function duplexAgentEmitAsyncTaskProgressSettled(mcpTaskId: string, stage: string): void;
export function duplexAgentSetAsyncTaskDelegationId(mcpTaskId: string, a2aTaskId: string): number;

// ---------------------------------------------------------------------------
// B05 — workflow：句柄生命周期（5）/ 构图含宿主节点与条件路由（7）/ 异步执行（2）。
// 执行面只有异步形态（`workflowInvokeAsync` / `workflowStream`）——同步 invoke 在
// ArkTS 主线程上必然死锁（引擎 await 宿主节点回调、回调却只能在主线程跑）。
// ---------------------------------------------------------------------------
export function workflowCreate(cardJson: string): number;
export function workflowDestroy(handle: number): void;
export function workflowGetCard(handle: number): string;
export function workflowIsStreaming(handle: number): number;
export function workflowGetEndCompId(handle: number): string;
export function workflowSetStartComp(
  handle: number,
  compId: string,
  nodeBody: (inputsJson: string) => string,
  argsJson?: string,
): string;
export function workflowAddComponent(
  handle: number,
  compId: string,
  nodeBody: (inputsJson: string) => string,
  argsJson?: string,
): string;
export function workflowSetEndComp(
  handle: number,
  compId: string,
  nodeBody: (inputsJson: string) => string,
  argsJson?: string,
): string;
export function workflowAddConnection(handle: number, sourceJson: string, targetCompId: string): string;
export function workflowAddStreamConnection(handle: number, sourceCompId: string, targetCompId: string): string;
export function workflowAddConditionalConnection(
  handle: number,
  sourceCompId: string,
  router: (sourceOutputJson: string) => string,
): string;
export function workflowDraw(handle: number, title: string, expandSubgraphJson?: string): string;
export function workflowInvokeAsync(
  handle: number,
  inputsJson: string,
  sessionId: string | undefined,
  onDone: (outputJson: string) => void,
): string;
export function workflowStream(
  handle: number,
  inputsJson: string,
  sessionId: string | undefined,
  streamModesJson: string | undefined,
  onChunk: (type: string, payloadJson: string) => void,
): string;

// ============================================================
// B06 — store: `store::kv` (11) + `store::checkpoint` (9)
//
// Two domain prefixes (spec §3): `kv*` and `checkpoint*`. Handles are plain
// `number`s. Complex args/returns are JSON strings (spec §4); the KV value
// encoding matches jni's `RedisValue` rules (Null/Bool/number/string/array/
// object; binary reads back as lossy UTF-8).
//
// Boolean/number-returning faces (`kvExists`, `kvSetExclusive`,
// `checkpointExists`, `kvDeleteBatch`) follow the crate's M2 convention: they
// return a plain number and collapse a failure to `0` — there is no error
// channel on those shapes (`kvGet` / `kvGetByPrefix` do have one).
// ============================================================

// --- store::kv ---
export function kvConnect(configJson: string): number;
export function kvDispose(handle: number): void;
export function kvPut(handle: number, key: string, valueJson: string): string;
export function kvGet(handle: number, key: string): string;
export function kvExists(handle: number, key: string): number;
export function kvDelete(handle: number, key: string): string;
export function kvSetExclusive(
  handle: number,
  key: string,
  valueJson: string,
  expirySecs?: number,
): number;
export function kvGetByPrefix(handle: number, prefix: string): string;
export function kvDeleteByPrefix(handle: number, prefix: string, batchSize?: number): string;
export function kvGetBatch(handle: number, keysJson: string): string;
export function kvDeleteBatch(handle: number, keysJson: string, batchSize?: number): number;

// --- store::checkpoint ---
export function checkpointCreate(configJson: string): number;
export function checkpointDispose(handle: number): void;
export function checkpointSave(handle: number, sessionId: string, snapshotJson: string): string;
export function checkpointLoad(handle: number, sessionId: string): string;
export function checkpointExists(handle: number, sessionId: string): number;
export function checkpointDelete(handle: number, sessionId: string): string;
export function checkpointRelease(handle: number, sessionId: string): string;
export function checkpointSetDefault(handle: number): string;
export function checkpointGetDefault(): number;

// --- multi_agent ---
// 团队句柄：create 收 `{kind, card, config?}`（kind = "handoff" | "hierarchical" |
// "hierarchical_tools"；后两者各自要求 config.supervisor_agent / config.root_agent）。
// addAgent 收 `{kind:"react"|"supervisor", card, …}`；成员登记前须 runnerStart()。
// 执行面一律异步：invokeAsync / stream / sendAsync 立即回 `{"result_type":"started"}`，
// 结果经回调送回；publish 是同步面（只入队）。
export function multiAgentCreate(configJson: string): number;
export function multiAgentDestroy(handle: number): void;
export function multiAgentGetCard(handle: number): string;
export function multiAgentConfigure(handle: number, configJson: string): string;
export function multiAgentStart(handle: number): string;
export function multiAgentStop(handle: number): string;
export function multiAgentIsRunning(handle: number): number;
export function multiAgentAddAgent(handle: number, providerJson: string): string;
export function multiAgentRemoveAgent(handle: number, agentId: string): string;
export function multiAgentListAgents(handle: number): string;
export function multiAgentGetAgentCount(handle: number): number;
export function multiAgentGetAgentCard(handle: number, agentId: string): string;
export function multiAgentInvokeAsync(
  handle: number,
  messageJson: string,
  onDone: (resultJson: string) => void,
): string;
export function multiAgentStream(
  handle: number,
  messageJson: string,
  onChunk: (type: string, payloadJson: string) => void,
): string;
export function multiAgentSendAsync(
  handle: number,
  messageJson: string,
  recipient: string,
  sender: string,
  sessionId?: string,
  timeoutSecs?: number,
  onDone: (resultJson: string) => void,
): string;
export function multiAgentPublish(
  handle: number,
  messageJson: string,
  topicId: string,
  sender: string,
  sessionId?: string,
): string;
export function multiAgentSubscribe(handle: number, agentId: string, topic: string): string;
export function multiAgentUnsubscribe(handle: number, agentId: string, topic: string): string;
export function multiAgentListSubscriptions(handle: number, agentId?: string): string;
export function multiAgentGetSubscriptionCount(handle: number): number;

// --- memory::external (B08) ---
// The only reachable memory surface: the concrete mem0 provider. The three
// engines (long_term / graph / lite) and `dreaming` are not constructible
// outside openjiuwen-core, so they are deliberately not exposed.
export function memoryCreateMem0Provider(
  apiKey: string,
  userId?: string,
  agentId?: string,
  rerank?: boolean,
): number;
export function memoryDestroyMem0Provider(handle: number): void;
export function memoryInitializeMem0Provider(handle: number, contextJson?: string): string;
export function memoryGetMem0ProviderName(handle: number): string;
export function memoryIsMem0ProviderAvailable(handle: number): number;
export function memoryIsMem0ProviderInitialized(handle: number): number;
export function memoryGetMem0ProviderToolSchemas(handle: number): string;
export function memoryGetMem0ProviderSystemPromptBlock(handle: number): string;
export function memoryHandleMem0ProviderToolCall(
  handle: number,
  toolName: string,
  argsJson?: string,
): string;
export function memoryPrefetchMem0Provider(
  handle: number,
  query: string,
  contextJson?: string,
): string;
export function memorySyncMem0ProviderTurn(
  handle: number,
  userMessage: string,
  assistantMessage: string,
  contextJson?: string,
): string;
export function memoryNotifyMem0ProviderSessionEnd(handle: number, messagesJson: string): string;
export function memoryShutdownMem0Provider(handle: number): string;
export function memoryQueueMem0ProviderPrefetch(
  handle: number,
  query: string,
  topK?: number,
): string;

// ---- session (B09) ----
// Live-session bridges, addressed by the SESSION ID the host already passed to
// `duplexAgentInvoke` / `agentStream` (a session is created by the scheduler
// during a run — the host never constructs one). Mirrors jni's five wired
// `JniAgentSessionApi` natives; jni's handle-based reserve methods are not
// ported. Env / state reads return the value as a JSON document, `"null"` when
// the key is unset.
export function sessionWriteStream(sessionId: string, dataJson: string): string;
export function sessionGetEnv(sessionId: string, key: string): string;
export function sessionGetState(sessionId: string, key: string): string;
export function sessionUpdateState(sessionId: string, stateJson: string): string;
export function sessionMarkSuperseded(
  sessionId: string,
  hostTaskId?: string,
  abandonedCallId?: string,
): void;

// ---- tools (B09) ----
// The pure metadata face. Register / dispatch / list live on the agent and
// `runner` faces (`agentAddTool` / `agentInvoke` / `runnerAddCallbackTool` /
// `runnerListResources`); `tools::service_api` is not exposed by core.
export function toolParseCard(cardJson: string): string;
export function toolBuildOpenaiTool(cardJson: string): string;
export function toolGetTaskSupport(toolMapJson: string): string;

// ---- plugin (B11) ----
// The host-side dylib plugin runtime: read `plugin.json` config → dlopen the
// .so → create an instance → init → call its context-engine / tool-search
// face. jni has no plugin natives (the OHOS app loads the .so), so this whole
// surface is napi-originated. All calls are synchronous; JSON is the boundary
// format. A `0` handle means the create failed.
export function pluginGetAbiVersion(): number;
export function pluginCreateManager(pathsJson: string): number;
export function pluginLoadSlots(managerHandle: number, slotsJson: string): string;
export function pluginGetExternalLibrary(managerHandle: number, slot: string): string;
export function pluginDestroyManager(managerHandle: number): void;
export function pluginCreateInstance(managerHandle: number, slot: string): number;
export function pluginInitializeInstance(
  instanceHandle: number,
  sessionId: string,
  modelPolicyJson: string,
  userDataRoot: string,
): string;
export function pluginCompact(instanceHandle: number, input: string): string;
export function pluginAssemble(instanceHandle: number, input: string): string;
export function pluginSearchTool(instanceHandle: number, query: string): string;
export function pluginDestroyInstance(instanceHandle: number): void;

// ---- remoteAgentAccess (B11) ----
// The six natives jni exposes over `StreamingRemoteAgent`. Divergence: jni's
// `nativeCreate` resolves the endpoint by calling back into Java; napi has no
// per-thread attach, so the endpoint is passed as data (a `RemoteClientConfig`
// JSON + an optional baseUrl) and the transport provider is built natively.
// `remoteAgentAccessInvokeStreaming` is form A — it returns
// `{"result_type":"started"}` immediately; each `RemoteStreamFrame` arrives via
// `onFrame(frameJson)`, and a terminal `{"result_type":"stream_end","data":…}`
// frame closes the stream.
export function remoteAgentAccessCreate(
  agentId: string,
  streamingEnabled: boolean,
  clientConfigJson: string,
  baseUrl?: string,
): number;
export function remoteAgentAccessInvoke(
  handle: number,
  inputsJson: string,
  timeoutSeconds?: number,
): string;
export function remoteAgentAccessInvokeStreaming(
  handle: number,
  inputsJson: string,
  onFrame: (frameJson: string) => void,
): string;
export function remoteAgentAccessCancel(handle: number, taskId: string): number;
export function remoteAgentAccessStop(handle: number): void;
export function remoteAgentAccessDestroy(handle: number): void;
