// AUTHORITATIVE type declaration for the openjiuwen-napi SDK native module
// (libjiuwenrust_napi.so). This file at the crate root is the single source
// of truth for the ArkTS-facing NAPI surface; it MUST stay in lockstep with
// the methods registered in `src/lib.rs` (module_register) and with the
// per-arg arity/return type of each `*_cb` in `src/*.rs` (NAPI reads argv
// positionally and ignores extra args, so declared params must match the
// documented contract, and optional params MUST be declared `?` so ArkTS
// callers can omit them).
//
// Distribution: a `dist.ps1` build step cross-compiles the `.so` and stages it
// + THIS file into `sdk/` HAR project, packed as `openjiuwen.har`
// (openjiuwen/oh-package.json5 + Index.ets re-export + libs/<abi>/.so +
// cpp/types/.../index.d.ts). App developers depend on the HAR and import by
// PACKAGE name, not the raw .so:
//   import * as jiuwen from 'openjiuwen';
//   jiuwen.add(2, 3)
//   jiuwen.createReActAgent('id', 'name', 'desc')
// `examples/demo_napi_hap` is a pure consumer — its `entry/oh-package.json5`
// has `"openjiuwen": "file:../../../sdk/openjiuwen/build/default/outputs/default/openjiuwen.har"`,
// and it has NO local `cpp/types` or `libs/` (both come from the HAR).
// Signatures here are the REAL contract (verified against each `*_cb`).
//
// Boundary protocol: every method (except `add`, the M1 spike, and the
// handle-returning `*Create` methods which return a number/string id) takes
// JSON-string positional args and returns a JSON-string. Three return shapes:
//   1. success: a serialized Value (e.g. {"output":"...","result_type":"answer"})
//   2. core error: BaseError::to_dict() (includes result_type:"error")
//   3. boundary error: {"code":number,"message":string,"result_type":"error"}
// ArkTS parses with JSON.parse and dispatches on result_type.

// ---- M1 toolchain spike ----
export function add(a: number, b: number): number;

// ---- M2 ReAct agent (sync) ----
// createReActAgent(id, name, description) builds an AgentCard (card_json is a
// JSON string that can also be passed via configure after a bare create).
export function createReActAgent(agentId: string, name: string, description: string): string;
export function configure(agentId: string, configJson: string): void;
export function invoke(agentId: string, inputsJson: string, conversationId?: string): string;
export function getCard(agentId: string): string;
export function destroy(agentId: string): void;
export function addTool(agentId: string, toolCardJson: string): string;

// ---- M3 streaming + callback tool (tsfn) ----
export function stream(
  agentId: string,
  query: string,
  conversationId: string,
  onChunk: (type: string, payload: string) => void,
): string;
export function addCallbackTool(
  agentId: string,
  toolCardJson: string,
  arkTsFn: (inputsJson: string) => string,
): string;

// ---- Custom model callback bridge ----
export type CustomModelEventType = 'chunk' | 'completed' | 'failed' | 'cancelled';
export function registerCustomModel(
  clientId: string,
  submit: (requestJson: string) => void,
  cancel?: (callId: string) => void,
): string;
export function emitCustomModelEvent(
  callId: string,
  eventType: CustomModelEventType,
  payloadJson: string,
): number;
export function unregisterCustomModel(clientId: string): number;

// ---- M4 sysop (local fs/code/shell) ----
export function sysCreate(configJson: string): number;
export function sysDestroy(handle: number): void;
export function sysReadFile(handle: number, path: string, encoding?: string): string;
export function sysWriteFile(handle: number, path: string, content: string): string;
export function sysListFiles(handle: number, dir: string, pattern: string): string;
export function sysSearchFiles(handle: number, path: string, pattern: string, recursive?: boolean, depth?: number): string;
export function sysExecuteCode(handle: number, language: string, code: string): string;
export function sysExecuteCmd(handle: number, command: string, cwd: string, timeoutMs: number): string;

// ---- M4 model (LLM invoke/stream/generate + call-id) ----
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

// ---- M4 controller-agent ----
export function createControllerAgent(cardJson: string, configJson: string): string;
export function controllerInvoke(agentId: string, inputsJson: string, conversationId?: string): string;
export function controllerStream(agentId: string, inputsJson: string, conversationId?: string): string;
export function controllerGetCard(agentId: string): string;
export function controllerDestroy(agentId: string): void;

// ---- M4 context-engine ----
export function ceCreate(configJson: string): string;
export function ceDispose(handle: string): void;
export function ceCreateContext(
  handle: string,
  contextId: string,
  sessionId: string,
  processorsJson: string,
  historyJson: string,
  tokenCounterJson: string,
): string;
export function ceGetContext(handle: string, contextId: string, sessionId: string): string;
export function ceSaveContexts(handle: string, sessionId: string, contextIdsJson: string): void;
export function ceContextSize(handle: string): number;
export function ceGetMessages(handle: string): string;
export function ceAddMessages(handle: string, messagesJson: string): string;
export function ceSetMessages(handle: string, messagesJson: string): void;
export function ceContextPopMessages(handle: string, size: number, withHistory: boolean): string;
export function ceClearMessages(handle: string, withHistory: boolean): void;
export function ceContextSessionId(handle: string): string;
export function ceContextContextId(handle: string): string;
export function ceContextStatistic(handle: string): string;
export function ceGetContextWindow(
  handle: string,
  systemMsgsJson: string,
  toolsJson: string,
  windowSizeJson: string,
  dialogueRoundJson: string,
  kwargsJson: string,
): string;
export function ceContextCompress(handle: string, processorTypesJson: string, kwargsJson: string): string;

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
