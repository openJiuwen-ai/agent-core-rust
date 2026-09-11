// openjiuwen-agent-core Native SDK — package entry (HAR `main`).
//
// Re-exports the full NAPI surface from the native module so app developers can
// import by package name instead of the raw .so:
//   import * as jiuwen from 'openjiuwen';            // package (HAR) name
//   import { stream, addCallbackTool } from 'openjiuwen';
// The .so is bundled into the HAR under libs/arm64-v8a/, and the type surface
// is resolved via cpp/types/libjiuwenrust_napi/index.d.ts (declared as a file:
// dep in oh-package.json5). Keep the export list in lockstep with the crate-root
// index.d.ts — both derive from src/lib.rs module_register.
export { add,createReActAgent,configure,invoke,getCard,destroy,addTool,stream,addCallbackTool,registerCustomModel,emitCustomModelEvent,unregisterCustomModel,sysCreate,sysDestroy,sysReadFile,sysWriteFile,sysListFiles,sysSearchFiles,sysExecuteCode,sysExecuteCmd,modelCreate,modelInvoke,modelStream,modelDestroy,modelGenerateImage,modelGenerateSpeech,modelGenerateVideo,modelCallIdSet,modelCallIdGet,modelCallIdClear,runnerStart,runnerStop,runnerIsStarted,runnerRelease,runnerSetConfig,runnerRunAgent,runnerRunAgentStreaming,runnerGenerateWorkflowKey,runnerAddCallbackTool,mcpCreate,mcpConnect,mcpDisconnect,mcpListTools,mcpCallTool,mcpSendCustomRequest,mcpDestroy,mcpAttachToAgent,mcpAttachToAgentAsync,createControllerAgent,controllerInvoke,controllerStream,controllerGetCard,controllerDestroy,ceCreate,ceDispose,ceCreateContext,ceGetContext,ceSaveContexts,ceContextSize,ceGetMessages,ceAddMessages,ceSetMessages,ceContextPopMessages,ceClearMessages,ceContextSessionId,ceContextContextId,ceContextStatistic,ceGetContextWindow,ceContextCompress,a2aCreate,a2aDestroy,a2aSendMessage,a2aGetTask,a2aCancelTask,a2aSendStreamingStart,a2aPollEvent,a2aSendStreamingStop,a2aFetchAgentCard,a2aMergeEvents,a2aFromA2aResponse,a2aResolveServiceBaseUrl,a2aNormalizeJsonRpcUrl,a2aFromAgentCard,a2aBuildSendMessageRequest,a2aFromA2aMessage,a2aExtractTextFromParts,a2aAppendJsonRpcPath } from 'libjiuwenrust_napi.so';
