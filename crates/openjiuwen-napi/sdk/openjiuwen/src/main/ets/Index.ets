// openjiuwen-agent-core Native SDK — package entry (HAR `main`).
//
// Re-exports the full NAPI surface from the native module so app developers can
// import by package name instead of the raw .so:
//   import * as jiuwen from 'openjiuwen';            // package (HAR) name
//   import { stream, addCallbackTool } from 'openjiuwen';
// The .so is bundled into the HAR under libs/arm64-v8a/, and the type surface
// is resolved via cpp/types/libjiuwenrust_napi/index.d.ts (declared as a file:
// dep in oh-package.json5). Keep the export list in lockstep with the crate-root
// index.d.ts — both derive from the per-module `*_property_descriptors()` wired
// into `module_registration::module_init`. Re-export is BY EXPLICIT NAME: a name
// missing here is `undefined` at the app layer. Enforced by
// crates/openjiuwen-napi/tests/arch_napi_naming.rs.
export {agentCreate,agentConfigure,agentInvoke,agentGetCard,agentDestroy,agentAddTool,agentStream,agentAddCallbackTool,modelRegisterCustom,modelEmitCustomEvent,modelUnregisterCustom,sysOperationCreate,sysOperationDestroy,sysOperationReadFile,sysOperationWriteFile,sysOperationListFiles,sysOperationSearchFiles,sysOperationExecuteCode,sysOperationExecuteCmd,modelCreate,modelInvoke,modelStream,modelDestroy,modelGenerateImage,modelGenerateSpeech,modelGenerateVideo,modelCallIdSet,modelCallIdGet,modelCallIdClear,runnerStart,runnerStop,runnerIsStarted,runnerRelease,runnerSetConfig,runnerRunAgent,runnerRunAgentStreaming,runnerGenerateWorkflowKey,runnerAddCallbackTool,mcpCreate,mcpConnect,mcpDisconnect,mcpListTools,mcpCallTool,mcpSendCustomRequest,mcpDestroy,mcpAttachToAgent,mcpAttachToAgentAsync,controllerCreate,controllerInvoke,controllerStream,controllerGetCard,controllerDestroy,contextEngineCreate,contextEngineDispose,contextCreate,contextGet,contextSave,contextSize,contextGetMessages,contextAddMessages,contextSetMessages,contextPopMessages,contextClearMessages,contextSessionId,contextId,contextStatistic,contextGetWindow,contextCompress,a2aCreate,a2aDestroy,a2aSendMessage,a2aGetTask,a2aCancelTask,a2aSendStreamingStart,a2aPollEvent,a2aSendStreamingStop,a2aFetchAgentCard,a2aMergeEvents,a2aFromA2aResponse,a2aResolveServiceBaseUrl,a2aNormalizeJsonRpcUrl,a2aFromAgentCard,a2aBuildSendMessageRequest,a2aFromA2aMessage,a2aExtractTextFromParts,a2aAppendJsonRpcPath,a2aServerStart,a2aServerStop,a2aServerIsRunning,a2aServerRegisterHandler,a2aServerUnregisterHandler,a2aServerEmitStreamFrame,a2aServerEmitStreamEnd,a2aServerRegisterExecutor,a2aServerSetTaskStoreInMemory,a2aServerSetTaskStoreRedis,a2aServerHandleRequest,a2aServerCancelTaskExecution,a2aServerBuildJsonRpcCard,a2aServerBuildRequestContext,a2aServerConvertMessage} from 'libjiuwenrust_napi.so';
