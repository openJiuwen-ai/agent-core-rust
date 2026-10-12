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
  arkTsFn: (inputsJson: string) => string,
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
export function sysOperationListFiles(handle: number, dir: string, pattern: string): string;
export function sysOperationSearchFiles(handle: number, path: string, pattern: string, recursive?: boolean, depth?: number): string;
export function sysOperationExecuteCode(handle: number, language: string, code: string): string;
export function sysOperationExecuteCmd(handle: number, command: string, cwd: string, timeoutMs: number): string;

// ---- model (LLM invoke/stream/generate + call-id) ----
export function modelCreate(clientConfigJson: string, requestConfigJson?: string): string;
export function modelInvoke(handle: string, messagesJson: string, toolsJson?: string, modelName?: string, override?: string): string;
export function modelStream(handle: string, messagesJson: string, toolsJson?: string, modelName?: string, override?: string): string;
export function modelDestroy(handle: string): void;
export function modelGenerateImage(handle: string, messagesJson: string, modelName?: string, size?: string, negativePrompt?: string, n?: string, promptExtend?: string, watermark?: string, seed?: string): string;
export function modelGenerateSpeech(handle: string, messagesJson: string, modelName?: string, voice?: string, languageType?: string): string;
export function modelGenerateVideo(handle: string, messagesJson: string, imgUrl?: string, audioUrl?: string, modelName?: string, size?: string, resolution?: string, negativePrompt?: string): string;
export function modelCallIdSet(handle: string, callId: string): void;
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
  arkTsFn: (inputsJson: string) => string,
  toolCardJson: string,
  tag: string,
): string;

// ---- M4 mcp (MCP client) ----
export function mcpCreate(configJson: string): number;
export function mcpConnect(handle: number, retry?: number, timeout?: number): number;
export function mcpDisconnect(handle: number, timeout?: number): number;
export function mcpListTools(handle: number): string;
export function mcpCallTool(handle: number, toolName: string, argsJson: string): string;
export function mcpSendCustomRequest(handle: number, method: string, paramsJson: string): string;
export function mcpDestroy(handle: number): void;
// One-shot: connect an MCP client + register all its tools onto a ReAct agent
// so the LLM can call them. Returns JSON {server_id, attached:[{name,description}]}.
export function mcpAttachToAgent(handle: number, agentId: string, retry?: number, timeout?: number): string;
export function mcpAttachToAgentAsync(handle: number, agentId: string, retry: number, timeout: number, onDone: (summaryJson: string) => void): string;

// ---- controller ----
export function controllerCreate(cardJson: string, configJson: string): string;
export function controllerInvoke(agentId: string, inputsJson: string, conversationId?: string): string;
export function controllerStream(agentId: string, inputsJson: string, conversationId?: string): string;
export function controllerGetCard(agentId: string): string;
export function controllerDestroy(agentId: string): void;

// ---- context (engine handle + context objects) ----
export function contextEngineCreate(configJson: string): string;
export function contextEngineDispose(handle: string): void;
export function contextCreate(
  handle: string,
  contextId: string,
  sessionId: string,
  processorsJson: string,
  historyJson: string,
  tokenCounterJson: string,
): string;
export function contextGet(handle: string, contextId: string, sessionId: string): string;
export function contextSave(handle: string, sessionId: string, contextIdsJson: string): void;
export function contextSize(handle: string): number;
export function contextGetMessages(handle: string): string;
export function contextAddMessages(handle: string, messagesJson: string): string;
export function contextSetMessages(handle: string, messagesJson: string): void;
export function contextPopMessages(handle: string, size: number, withHistory: boolean): string;
export function contextClearMessages(handle: string, withHistory: boolean): void;
export function contextSessionId(handle: string): string;
export function contextId(handle: string): string;
export function contextStatistic(handle: string): string;
export function contextGetWindow(
  handle: string,
  systemMsgsJson: string,
  toolsJson: string,
  windowSizeJson: string,
  dialogueRoundJson: string,
  kwargsJson: string,
): string;
export function contextCompress(handle: string, processorTypesJson: string, kwargsJson: string): string;

// ---- M4 a2a client (pull-mode streaming; server deferred to M5) ----
export function a2aCreate(configJson: string): number;
export function a2aDestroy(handle: number): void;
export function a2aSendMessage(handle: number, requestJson: string, timeout: number): string;
export function a2aGetTask(handle: number, taskId: string, timeout: number): string;
export function a2aCancelTask(handle: number, taskId: string, timeout: number): string;
export function a2aSendStreamingStart(handle: number, requestJson: string, timeout: number): number;
export function a2aPollEvent(streamHandle: number, timeoutMs: number): string | null;
export function a2aSendStreamingStop(streamHandle: number): void;
export function a2aFetchAgentCard(baseUrl: string, path: string, authHeadersJson: string, timeoutSecs: number): string;
export function a2aMergeEvents(eventsJson: string): string;
export function a2aFromA2aResponse(responseJson: string): string;
export function a2aResolveServiceBaseUrl(cardJson: string): string;
export function a2aNormalizeJsonRpcUrl(url: string): string;
export function a2aFromAgentCard(cardJson: string): string;
export function a2aBuildSendMessageRequest(inputsJson: string): string;
export function a2aFromA2aMessage(messageJson: string): string;
export function a2aExtractTextFromParts(valueJson: string): string;
export function a2aAppendJsonRpcPath(baseUrl: string): string;
