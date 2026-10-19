use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatusCode {
    // ===== Generic =====
    Success,
    Error,
    // ===== Workflow =====
    WorkflowComponentIdInvalid,
    WorkflowComponentAbilityInvalid,
    WorkflowEdgeInvalid,
    WorkflowConditionEdgeInvalid,
    WorkflowComponentSchemaInvalid,
    WorkflowStreamEdgeInvalid,
    WorkflowExecuteInputInvalid,
    WorkflowExecuteSessionInvalid,
    WorkflowCompileError,
    WorkflowExecutionTimeout,
    WorkflowExecutionError,
    WorkflowInnerOrchestrationError,
    WorkflowComponentExecutionError,
    // ===== Component =====
    ComponentEndParamInvalid,
    ComponentBranchParamInvalid,
    ComponentBranchExecutionError,
    ExpressionSyntaxError,
    ExpressionEvalError,
    ArrayConditionError,
    NumberConditionError,
    ComponentLoopGroupParamInvalid,
    ComponentLoopSetVarParamInvalid,
    ComponentLoopExecutionError,
    ComponentLoopConditionExecutionError,
    ComponentLoopBreakExecutionError,
    ComponentLoopSetVarExecutionError,
    ComponentSubWorkflowParamInvalid,
    ComponentLlmTemplateConfigError,
    ComponentLlmResponseConfigInvalid,
    ComponentLlmConfigError,
    ComponentLlmInvokeCallFailed,
    ComponentLlmExecutionProcessError,
    ComponentLlmInitFailed,
    ComponentLlmTemplateProcessError,
    ComponentLlmConfigInvalid,
    ComponentIntentDetectionInputParamError,
    ComponentIntentDetectionLlmInitFailed,
    ComponentIntentDetectionInvokeCallFailed,
    ComponentQuestionerInputParamError,
    ComponentQuestionerConfigError,
    ComponentQuestionerInputInvalid,
    ComponentQuestionerStateInitFailed,
    ComponentQuestionerRuntimeError,
    ComponentQuestionerInvokeCallFailed,
    ComponentQuestionerExecutionProcessError,
    ComponentToolExecutionError,
    ComponentToolInputParamError,
    ComponentToolInitFailed,
    ComponentKnowledgeRetrievalInputParamError,
    ComponentKnowledgeRetrievalInvokeCallFailed,
    ComponentKnowledgeRetrievalEmbedModelInitError,
    ComponentKnowledgeRetrievalLlmModelInitError,
    ComponentMemoryWriteInputParamError,
    ComponentMemoryWriteInvokeCallFailed,
    ComponentMemoryRetrievalInputParamError,
    ComponentMemoryRetrievalInvokeCallFailed,
    // ===== Agent =====
    AgentToolNotFound,
    AgentToolExecutionError,
    AgentTaskNotSupport,
    AgentWorkflowExecutionError,
    AgentPromptParamError,
    AgentControllerInvokeCallFailed,
    AgentControllerRuntimeError,
    AgentSubTaskTypeNotSupport,
    AgentControllerUserInputProcessError,
    AgentControllerExecutionCallFailed,
    AgentControllerToolExecutionProcessError,
    AgentControllerTaskParamError,
    AgentControllerIntentParamError,
    AgentControllerTaskExecutionError,
    AgentControllerEventHandlerError,
    AgentControllerEventQueueError,
    // ===== Runner =====
    RunnerError,
    RunnerTerminationError,
    RunnerRunAgentError,
    RemoteAgentExecutionTimeout,
    RemoteAgentExecutionError,
    RemoteAgentResponseProcessError,
    MessageQueueInitiationError,
    MessageQueueTopicSubscriptionError,
    MessageQueueTopicMessageProductionError,
    MessageQueueMessageConsumeError,
    MessageQueueMessageProcessExecutionError,
    DistMessageQueueClientStartError,
    ResourceIdValueInvalid,
    ResourceTagValueInvalid,
    ResourceCardValueInvalid,
    ResourceProviderInvalid,
    ResourceValueInvalid,
    ResourceAddError,
    ResourceTagRemoveTagError,
    ResourceTagAddResourceTagError,
    ResourceTagRemoveResourceTagError,
    ResourceTagReplaceResourceTagError,
    ResourceTagFindResourceError,
    ResourceMcpServerParamInvalid,
    ResourceMcpServerConnectionError,
    ResourceMcpServerAddError,
    ResourceMcpServerRefreshError,
    ResourceMcpServerRemoveError,
    ResourceMcpToolGetError,
    // ===== Session =====
    SessionError,
    SessionNotFoundError,
    CompSessionInteractError,
    InteractionInputInvalid,
    CheckpointerPostWorkflowExecutionError,
    CheckpointerPreWorkflowExecutionError,
    CheckpointerInterruptAgentError,
    CheckpointerPostAgentExecutionError,
    CheckpointerConfigError,
    StreamWriterManagerAddWriterError,
    StreamWriterManagerRemoveWriterError,
    StreamWriterWriteStreamValidationError,
    StreamWriterWriteStreamError,
    StreamOutputFirstChunkIntervalTimeout,
    StreamOutputChunkIntervalTimeout,
    TracerWorkflowTraceError,
    TracerAgentTraceError,
    // ===== Graph =====
    GraphStateCommitError,
    DrawableGraphStartNodeInvalid,
    DrawableGraphEndNodeInvalid,
    DrawableGraphBreakNodeInvalid,
    DrawableGraphToMermaidInvalid,
    GraphStreamActorExecutionError,
    GraphVertexExecutionError,
    GraphVertexStreamCallTimeout,
    GraphVertexStreamCallError,
    PregelGraphNodeIdInvalid,
    PregelGraphNodeInvalid,
    PregelGraphEdgeInvalid,
    PregelGraphConditionEdgeInvalid,
    PregelGraphSuperStepExecutionError,
    // ===== MultiAgent =====
    AgentGroupAddRuntimeError,
    AgentGroupCreateRuntimeError,
    AgentGroupExecutionError,
    AgentGroupAgentNotFound,
    AgentGroupConfigInvalid,
    AgentGroupBusyInvalid,
    AgentGroupStateInvalid,
    // ===== Context =====
    ContextEngineError,
    ContextMessageProcessError,
    ContextExecutionError,
    ContextMessageInvalid,
    // ===== Retrieval =====
    RetrievalEmbeddingInputInvalid,
    RetrievalEmbeddingModelNotFound,
    RetrievalEmbeddingCallFailed,
    RetrievalEmbeddingResponseInvalid,
    RetrievalEmbeddingRequestCallFailed,
    RetrievalEmbeddingUnreachableCallFailed,
    RetrievalEmbeddingCallbackInvalid,
    RetrievalIndexingChunkSizeInvalid,
    RetrievalIndexingChunkOverlapInvalid,
    RetrievalIndexingTokenizerProcessError,
    RetrievalIndexingFileNotFound,
    RetrievalIndexingFormatNotSupport,
    RetrievalIndexingEmbedModelNotFound,
    RetrievalIndexingDimensionNotFound,
    RetrievalIndexingPathNotFound,
    RetrievalIndexingAddDocRuntimeError,
    RetrievalIndexingVectorFieldInvalid,
    RetrievalIndexingFetchError,
    RetrievalRetrieverModeNotSupport,
    RetrievalRetrieverScoreThresholdInvalid,
    RetrievalRetrieverEmbedModelNotFound,
    RetrievalRetrieverIndexTypeNotSupport,
    RetrievalRetrieverModeInvalid,
    RetrievalRetrieverCapabilityNotSupport,
    RetrievalRetrieverVectorStoreNotFound,
    RetrievalRetrieverCollectionNotFound,
    RetrievalRetrieverGraphRetrieverNotFound,
    RetrievalRetrieverLlmClientNotFound,
    RetrievalRetrieverTopKNotFound,
    RetrievalUtilsConfigFileNotFound,
    RetrievalUtilsPyyamlNotFound,
    RetrievalUtilsConfigFormatNotSupport,
    RetrievalUtilsConfigNotFound,
    RetrievalUtilsConfigProcessError,
    RetrievalVectorStorePathNotFound,
    RetrievalVectorStoreQueryInvalid,
    RetrievalKbParserNotFound,
    RetrievalKbChunkerNotFound,
    RetrievalKbIndexManagerNotFound,
    RetrievalKbVectorStoreNotFound,
    RetrievalKbIndexBuildExecutionError,
    RetrievalKbChunkIndexBuildExecutionError,
    RetrievalKbTripleIndexBuildExecutionError,
    RetrievalKbTripleExtractionProcessError,
    RetrievalKbDatabaseConfigInvalid,
    RetrievalRerankerRequestCallFailed,
    RetrievalRerankerUnreachableCallFailed,
    RetrievalRerankerInputInvalid,
    RetrievalQueryRewriterInputInvalid,
    RetrievalQueryRewriterLlmInvokeFailed,
    RetrievalQueryRewriterOutputInvalid,
    RetrievalQueryRewriterPromptNotFound,
    // ===== Memory =====
    MemoryRegisterStoreExecutionError,
    MemorySetConfigExecutionError,
    MemoryAddMemoryExecutionError,
    MemoryDeleteMemoryExecutionError,
    MemoryUpdateMemoryExecutionError,
    MemoryGetMemoryExecutionError,
    MemoryStoreInitFailed,
    MemoryConnectStoreExecutionError,
    MemoryStoreValidationInvalid,
    MemoryMigrateMemoryExecutionError,
    MemoryRegisterOperationValidationInvalid,
    MemoryInitError,
    MemoryGraphLanguageInvalid,
    MemoryGraphEmbeddingCallFailed,
    MemoryGraphEmbedModelNotFound,
    MemoryGraphInvokeLlmFailed,
    MemoryGraphPromptFilesMissing,
    // ===== Toolchain =====
    ToolchainAgentParamError,
    ToolchainOptimizerBackwardExecutionError,
    ToolchainOptimizerUpdateExecutionError,
    ToolchainOptimizerParamError,
    ToolchainEvaluatorExecutionError,
    ToolchainTrainerExecutionError,
    AgentRlRewardNameInvalid,
    AgentRlRewardNotFound,
    ToolchainMetaTemplateExecutionError,
    ToolchainFeedbackTemplateExecutionError,
    ToolchainBadCaseTemplateExecutionError,
    // ===== Foundation-Prompt =====
    PromptAssemblerVariableInitFailed,
    PromptAssemblerTemplateParamError,
    PromptTemplateRuntimeError,
    PromptTemplateNotFound,
    PromptTemplateInvalid,
    // ===== Model =====
    ModelProviderInvalid,
    ModelCallFailed,
    ModelServiceConfigError,
    ModelConfigError,
    ModelInvokeParamError,
    ModelClientConfigInvalid,
    // ===== Tool =====
    ToolCardInvalid,
    ToolStreamNotSupported,
    ToolInvokeNotSupported,
    ToolExecutionTimeout,
    ToolExecutionError,
    ToolRestfulApiCardConfigInvalid,
    ToolRestfulApiExecutionTimeout,
    ToolRestfulApiResponseSizeExceedLimit,
    ToolRestfulApiResponseError,
    ToolRestfulApiExecutionError,
    ToolRestfulApiResponseProcessError,
    ToolLocalFunctionFuncNotSupported,
    ToolLocalFunctionExecutionError,
    ToolMcpClientNotSupported,
    ToolMcpExecutionError,
    ToolOpenapiClientExecutionError,
    // ===== Common-Log =====
    CommonLogPathInvalid,
    CommonLogPathInitFailed,
    CommonLogConfigProcessError,
    CommonLogConfigInvalid,
    CommonLogExecutionRuntimeError,
    // ===== Store =====
    StoreVectorSchemaInvalid,
    StoreVectorDocInvalid,
    StoreVectorCollectionNotFound,
    // ===== Common =====
    ConfigError,
    ParamError,
    CommonSslContextInitFailed,
    CommonUserConfigProcessError,
    CommonJsonInputProcessError,
    CommonJsonExecutionProcessError,
    CommonUrlInputInvalid,
    CommonSslCertInvalid,
    // The memory storage codec's AES-GCM primitives (upstream
    // `common/security/crypt_utils.py`); they carry the Common band's codes.
    CommonEncryptionError,
    CommonDecryptionError,
    // ===== Schema =====
    SchemaValidateInvalid,
    SchemaFormatInvalid,
    // ===== Guardrail =====
    GuardrailBlocked,
    // ===== SysOperation =====
    SysOperationError,
    SysOperationManagerProcessError,
    SysOperationCardParamError,
    SysOperationFsExecutionError,
    SysOperationShellExecutionError,
    SysOperationCodeExecutionError,
    SysOperationRegistryError,
}

impl StatusCode {
    pub fn code(&self) -> i32 {
        match self {
            StatusCode::Success => 0,
            StatusCode::Error => -1,
            StatusCode::WorkflowComponentIdInvalid => 100010,
            StatusCode::WorkflowComponentAbilityInvalid => 100011,
            StatusCode::WorkflowEdgeInvalid => 100012,
            StatusCode::WorkflowConditionEdgeInvalid => 100013,
            StatusCode::WorkflowComponentSchemaInvalid => 100014,
            StatusCode::WorkflowStreamEdgeInvalid => 100015,
            StatusCode::WorkflowExecuteInputInvalid => 100016,
            StatusCode::WorkflowExecuteSessionInvalid => 100017,
            StatusCode::WorkflowCompileError => 100100,
            StatusCode::WorkflowExecutionTimeout => 100101,
            StatusCode::WorkflowExecutionError => 100102,
            StatusCode::WorkflowInnerOrchestrationError => 100053,
            StatusCode::WorkflowComponentExecutionError => 100054,
            StatusCode::ComponentEndParamInvalid => 100010,
            StatusCode::ComponentBranchParamInvalid => 101020,
            StatusCode::ComponentBranchExecutionError => 101021,
            StatusCode::ExpressionSyntaxError => 101024,
            StatusCode::ExpressionEvalError => 101025,
            StatusCode::ArrayConditionError => 101026,
            StatusCode::NumberConditionError => 101027,
            StatusCode::ComponentLoopGroupParamInvalid => 101030,
            StatusCode::ComponentLoopSetVarParamInvalid => 101031,
            StatusCode::ComponentLoopExecutionError => 101040,
            StatusCode::ComponentLoopConditionExecutionError => 101041,
            StatusCode::ComponentLoopBreakExecutionError => 101042,
            StatusCode::ComponentLoopSetVarExecutionError => 101043,
            StatusCode::ComponentSubWorkflowParamInvalid => 101150,
            StatusCode::ComponentLlmTemplateConfigError => 101000,
            StatusCode::ComponentLlmResponseConfigInvalid => 101001,
            StatusCode::ComponentLlmConfigError => 101002,
            StatusCode::ComponentLlmInvokeCallFailed => 101003,
            StatusCode::ComponentLlmExecutionProcessError => 101004,
            StatusCode::ComponentLlmInitFailed => 101005,
            StatusCode::ComponentLlmTemplateProcessError => 101006,
            StatusCode::ComponentLlmConfigInvalid => 101007,
            StatusCode::ComponentIntentDetectionInputParamError => 101050,
            StatusCode::ComponentIntentDetectionLlmInitFailed => 101051,
            StatusCode::ComponentIntentDetectionInvokeCallFailed => 101052,
            StatusCode::ComponentQuestionerInputParamError => 101070,
            StatusCode::ComponentQuestionerConfigError => 101071,
            StatusCode::ComponentQuestionerInputInvalid => 101072,
            StatusCode::ComponentQuestionerStateInitFailed => 101073,
            StatusCode::ComponentQuestionerRuntimeError => 101074,
            StatusCode::ComponentQuestionerInvokeCallFailed => 101075,
            StatusCode::ComponentQuestionerExecutionProcessError => 101076,
            StatusCode::ComponentToolExecutionError => 102000,
            StatusCode::ComponentToolInputParamError => 102001,
            StatusCode::ComponentToolInitFailed => 102002,
            StatusCode::ComponentKnowledgeRetrievalInputParamError => 102100,
            StatusCode::ComponentKnowledgeRetrievalInvokeCallFailed => 102101,
            StatusCode::ComponentKnowledgeRetrievalEmbedModelInitError => 102102,
            StatusCode::ComponentKnowledgeRetrievalLlmModelInitError => 102103,
            StatusCode::ComponentMemoryWriteInputParamError => 102120,
            StatusCode::ComponentMemoryWriteInvokeCallFailed => 102121,
            StatusCode::ComponentMemoryRetrievalInputParamError => 102130,
            StatusCode::ComponentMemoryRetrievalInvokeCallFailed => 102131,
            StatusCode::AgentToolNotFound => 120200,
            StatusCode::AgentToolExecutionError => 120001,
            StatusCode::AgentTaskNotSupport => 120002,
            StatusCode::AgentWorkflowExecutionError => 120003,
            StatusCode::AgentPromptParamError => 120004,
            StatusCode::AgentControllerInvokeCallFailed => 123000,
            StatusCode::AgentSubTaskTypeNotSupport => 123001,
            StatusCode::AgentControllerUserInputProcessError => 123002,
            StatusCode::AgentControllerRuntimeError => 123003,
            StatusCode::AgentControllerExecutionCallFailed => 123004,
            StatusCode::AgentControllerToolExecutionProcessError => 123005,
            StatusCode::AgentControllerTaskParamError => 120140,
            StatusCode::AgentControllerIntentParamError => 123007,
            StatusCode::AgentControllerTaskExecutionError => 120110,
            StatusCode::AgentControllerEventHandlerError => 120130,
            StatusCode::AgentControllerEventQueueError => 120120,
            StatusCode::RunnerError => 130000,
            StatusCode::RunnerTerminationError => 110002,
            StatusCode::RunnerRunAgentError => 130100,
            StatusCode::RemoteAgentExecutionTimeout => 110100,
            StatusCode::RemoteAgentExecutionError => 130300,
            StatusCode::RemoteAgentResponseProcessError => 110102,
            StatusCode::MessageQueueInitiationError => 110200,
            StatusCode::MessageQueueTopicSubscriptionError => 110210,
            StatusCode::MessageQueueTopicMessageProductionError => 110211,
            StatusCode::MessageQueueMessageConsumeError => 110212,
            StatusCode::MessageQueueMessageProcessExecutionError => 110213,
            StatusCode::DistMessageQueueClientStartError => 110300,
            StatusCode::ResourceIdValueInvalid => 110400,
            StatusCode::ResourceTagValueInvalid => 110401,
            StatusCode::ResourceCardValueInvalid => 110402,
            StatusCode::ResourceProviderInvalid => 130200,
            StatusCode::ResourceValueInvalid => 110404,
            StatusCode::ResourceAddError => 110430,
            StatusCode::ResourceTagRemoveTagError => 110480,
            StatusCode::ResourceTagAddResourceTagError => 110481,
            StatusCode::ResourceTagRemoveResourceTagError => 110482,
            StatusCode::ResourceTagReplaceResourceTagError => 110483,
            StatusCode::ResourceTagFindResourceError => 110484,
            StatusCode::ResourceMcpServerParamInvalid => 110510,
            StatusCode::ResourceMcpServerConnectionError => 110511,
            StatusCode::ResourceMcpServerAddError => 110512,
            StatusCode::ResourceMcpServerRefreshError => 110513,
            StatusCode::ResourceMcpServerRemoveError => 110514,
            StatusCode::ResourceMcpToolGetError => 110515,
            StatusCode::SessionError => 190000,
            StatusCode::SessionNotFoundError => 190001,
            StatusCode::CompSessionInteractError => 111005,
            StatusCode::InteractionInputInvalid => 111110,
            StatusCode::CheckpointerPostWorkflowExecutionError => 111120,
            StatusCode::CheckpointerPreWorkflowExecutionError => 111121,
            StatusCode::CheckpointerInterruptAgentError => 111122,
            StatusCode::CheckpointerPostAgentExecutionError => 111123,
            StatusCode::CheckpointerConfigError => 111124,
            StatusCode::StreamWriterManagerAddWriterError => 111130,
            StatusCode::StreamWriterManagerRemoveWriterError => 111131,
            StatusCode::StreamWriterWriteStreamValidationError => 111132,
            StatusCode::StreamWriterWriteStreamError => 111133,
            StatusCode::StreamOutputFirstChunkIntervalTimeout => 111134,
            StatusCode::StreamOutputChunkIntervalTimeout => 111135,
            StatusCode::TracerWorkflowTraceError => 111140,
            StatusCode::TracerAgentTraceError => 111141,
            StatusCode::GraphStateCommitError => 112030,
            StatusCode::DrawableGraphStartNodeInvalid => 112020,
            StatusCode::DrawableGraphEndNodeInvalid => 112021,
            StatusCode::DrawableGraphBreakNodeInvalid => 112022,
            StatusCode::DrawableGraphToMermaidInvalid => 112043,
            StatusCode::GraphStreamActorExecutionError => 112030,
            StatusCode::GraphVertexExecutionError => 112050,
            StatusCode::GraphVertexStreamCallTimeout => 112051,
            StatusCode::GraphVertexStreamCallError => 112052,
            StatusCode::PregelGraphNodeIdInvalid => 112100,
            StatusCode::PregelGraphNodeInvalid => 112101,
            StatusCode::PregelGraphEdgeInvalid => 112102,
            StatusCode::PregelGraphConditionEdgeInvalid => 112103,
            StatusCode::PregelGraphSuperStepExecutionError => 112104,
            StatusCode::AgentGroupAddRuntimeError => 132000,
            StatusCode::AgentGroupCreateRuntimeError => 132001,
            StatusCode::AgentGroupExecutionError => 132002,
            StatusCode::AgentGroupAgentNotFound => 132003,
            StatusCode::AgentGroupConfigInvalid => 132004,
            StatusCode::AgentGroupBusyInvalid => 132005,
            StatusCode::AgentGroupStateInvalid => 132006,
            StatusCode::ContextEngineError => 140000,
            StatusCode::ContextMessageProcessError => 153000,
            StatusCode::ContextExecutionError => 153001,
            StatusCode::ContextMessageInvalid => 153003,
            StatusCode::RetrievalEmbeddingInputInvalid => 155000,
            StatusCode::RetrievalEmbeddingModelNotFound => 155001,
            StatusCode::RetrievalEmbeddingCallFailed => 155002,
            StatusCode::RetrievalEmbeddingResponseInvalid => 155003,
            StatusCode::RetrievalEmbeddingRequestCallFailed => 155004,
            StatusCode::RetrievalEmbeddingUnreachableCallFailed => 155005,
            StatusCode::RetrievalEmbeddingCallbackInvalid => 155006,
            StatusCode::RetrievalIndexingChunkSizeInvalid => 155100,
            StatusCode::RetrievalIndexingChunkOverlapInvalid => 155101,
            StatusCode::RetrievalIndexingTokenizerProcessError => 155102,
            StatusCode::RetrievalIndexingFileNotFound => 155103,
            StatusCode::RetrievalIndexingFormatNotSupport => 155104,
            StatusCode::RetrievalIndexingEmbedModelNotFound => 155105,
            StatusCode::RetrievalIndexingDimensionNotFound => 155106,
            StatusCode::RetrievalIndexingPathNotFound => 155107,
            StatusCode::RetrievalIndexingAddDocRuntimeError => 155108,
            StatusCode::RetrievalIndexingVectorFieldInvalid => 155109,
            StatusCode::RetrievalIndexingFetchError => 155110,
            StatusCode::RetrievalRetrieverModeNotSupport => 155200,
            StatusCode::RetrievalRetrieverScoreThresholdInvalid => 155201,
            StatusCode::RetrievalRetrieverEmbedModelNotFound => 155202,
            StatusCode::RetrievalRetrieverIndexTypeNotSupport => 155203,
            StatusCode::RetrievalRetrieverModeInvalid => 155204,
            StatusCode::RetrievalRetrieverCapabilityNotSupport => 155205,
            StatusCode::RetrievalRetrieverVectorStoreNotFound => 155206,
            StatusCode::RetrievalRetrieverCollectionNotFound => 155207,
            StatusCode::RetrievalRetrieverGraphRetrieverNotFound => 155208,
            StatusCode::RetrievalRetrieverLlmClientNotFound => 155209,
            StatusCode::RetrievalRetrieverTopKNotFound => 155210,
            StatusCode::RetrievalUtilsConfigFileNotFound => 155300,
            StatusCode::RetrievalUtilsPyyamlNotFound => 155301,
            StatusCode::RetrievalUtilsConfigFormatNotSupport => 155302,
            StatusCode::RetrievalUtilsConfigNotFound => 155303,
            StatusCode::RetrievalUtilsConfigProcessError => 155304,
            StatusCode::RetrievalVectorStorePathNotFound => 155400,
            StatusCode::RetrievalVectorStoreQueryInvalid => 155400,
            StatusCode::RetrievalKbParserNotFound => 155500,
            StatusCode::RetrievalKbChunkerNotFound => 155501,
            StatusCode::RetrievalKbIndexManagerNotFound => 155502,
            StatusCode::RetrievalKbVectorStoreNotFound => 155503,
            StatusCode::RetrievalKbIndexBuildExecutionError => 155504,
            StatusCode::RetrievalKbChunkIndexBuildExecutionError => 155505,
            StatusCode::RetrievalKbTripleIndexBuildExecutionError => 155506,
            StatusCode::RetrievalKbTripleExtractionProcessError => 155507,
            StatusCode::RetrievalKbDatabaseConfigInvalid => 155508,
            StatusCode::RetrievalRerankerRequestCallFailed => 155600,
            StatusCode::RetrievalRerankerUnreachableCallFailed => 155601,
            StatusCode::RetrievalRerankerInputInvalid => 155602,
            StatusCode::RetrievalQueryRewriterInputInvalid => 155603,
            StatusCode::RetrievalQueryRewriterLlmInvokeFailed => 155604,
            StatusCode::RetrievalQueryRewriterOutputInvalid => 155605,
            StatusCode::RetrievalQueryRewriterPromptNotFound => 155606,
            StatusCode::MemoryRegisterStoreExecutionError => 158000,
            StatusCode::MemorySetConfigExecutionError => 158001,
            StatusCode::MemoryAddMemoryExecutionError => 158002,
            StatusCode::MemoryDeleteMemoryExecutionError => 158003,
            StatusCode::MemoryUpdateMemoryExecutionError => 158004,
            StatusCode::MemoryGetMemoryExecutionError => 158005,
            StatusCode::MemoryStoreInitFailed => 158006,
            StatusCode::MemoryConnectStoreExecutionError => 158007,
            StatusCode::MemoryStoreValidationInvalid => 158008,
            StatusCode::MemoryMigrateMemoryExecutionError => 158009,
            StatusCode::MemoryRegisterOperationValidationInvalid => 158010,
            StatusCode::MemoryInitError => 158011,
            StatusCode::MemoryGraphLanguageInvalid => 158200,
            StatusCode::MemoryGraphEmbeddingCallFailed => 158201,
            StatusCode::MemoryGraphEmbedModelNotFound => 158202,
            StatusCode::MemoryGraphInvokeLlmFailed => 158203,
            StatusCode::MemoryGraphPromptFilesMissing => 158204,
            StatusCode::ToolchainAgentParamError => 170000,
            StatusCode::ToolchainOptimizerBackwardExecutionError => 170001,
            StatusCode::ToolchainOptimizerUpdateExecutionError => 170002,
            StatusCode::ToolchainOptimizerParamError => 170003,
            StatusCode::ToolchainEvaluatorExecutionError => 170004,
            StatusCode::ToolchainTrainerExecutionError => 170005,
            StatusCode::AgentRlRewardNameInvalid => 172070,
            StatusCode::AgentRlRewardNotFound => 172071,
            StatusCode::ToolchainMetaTemplateExecutionError => 173000,
            StatusCode::ToolchainFeedbackTemplateExecutionError => 173001,
            StatusCode::ToolchainBadCaseTemplateExecutionError => 173002,
            StatusCode::PromptAssemblerVariableInitFailed => 180000,
            StatusCode::PromptAssemblerTemplateParamError => 180001,
            StatusCode::PromptTemplateRuntimeError => 180002,
            StatusCode::PromptTemplateNotFound => 180003,
            StatusCode::PromptTemplateInvalid => 180004,
            StatusCode::ModelProviderInvalid => 181001,
            StatusCode::ModelCallFailed => 181002,
            StatusCode::ModelServiceConfigError => 181000,
            StatusCode::ModelConfigError => 181003,
            StatusCode::ModelInvokeParamError => 181004,
            StatusCode::ModelClientConfigInvalid => 181005,
            StatusCode::ToolCardInvalid => 182000,
            StatusCode::ToolStreamNotSupported => 182010,
            StatusCode::ToolInvokeNotSupported => 182011,
            StatusCode::ToolExecutionTimeout => 182012,
            StatusCode::ToolExecutionError => 182100,
            StatusCode::ToolRestfulApiCardConfigInvalid => 182100,
            StatusCode::ToolRestfulApiExecutionTimeout => 182101,
            StatusCode::ToolRestfulApiResponseSizeExceedLimit => 182102,
            StatusCode::ToolRestfulApiResponseError => 182103,
            StatusCode::ToolRestfulApiExecutionError => 182104,
            StatusCode::ToolRestfulApiResponseProcessError => 182105,
            StatusCode::ToolLocalFunctionFuncNotSupported => 182200,
            StatusCode::ToolLocalFunctionExecutionError => 182205,
            StatusCode::ToolMcpClientNotSupported => 182300,
            StatusCode::ToolMcpExecutionError => 182301,
            StatusCode::ToolOpenapiClientExecutionError => 182400,
            StatusCode::CommonLogPathInvalid => 183000,
            StatusCode::CommonLogPathInitFailed => 183001,
            StatusCode::CommonLogConfigProcessError => 183002,
            StatusCode::CommonLogConfigInvalid => 183003,
            StatusCode::CommonLogExecutionRuntimeError => 183004,
            StatusCode::StoreVectorSchemaInvalid => 186000,
            StatusCode::StoreVectorDocInvalid => 186001,
            StatusCode::StoreVectorCollectionNotFound => 186002,
            StatusCode::ConfigError => 188000,
            StatusCode::ParamError => 188001,
            StatusCode::CommonSslContextInitFailed => 188000,
            StatusCode::CommonUserConfigProcessError => 188001,
            StatusCode::CommonJsonInputProcessError => 188002,
            StatusCode::CommonJsonExecutionProcessError => 188003,
            StatusCode::CommonUrlInputInvalid => 188004,
            StatusCode::CommonSslCertInvalid => 188005,
            StatusCode::CommonEncryptionError => 188006,
            StatusCode::CommonDecryptionError => 188007,
            StatusCode::SchemaValidateInvalid => 189001,
            StatusCode::SchemaFormatInvalid => 189002,
            StatusCode::GuardrailBlocked => 190000,
            StatusCode::SysOperationError => 199000,
            StatusCode::SysOperationManagerProcessError => 199001,
            StatusCode::SysOperationCardParamError => 199002,
            StatusCode::SysOperationFsExecutionError => 199003,
            StatusCode::SysOperationShellExecutionError => 199004,
            StatusCode::SysOperationCodeExecutionError => 199005,
            StatusCode::SysOperationRegistryError => 199006,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            StatusCode::Success => "SUCCESS",
            StatusCode::Error => "ERROR",
            StatusCode::WorkflowComponentIdInvalid => "WORKFLOW_COMPONENT_ID_INVALID",
            StatusCode::WorkflowComponentAbilityInvalid => "WORKFLOW_COMPONENT_ABILITY_INVALID",
            StatusCode::WorkflowEdgeInvalid => "WORKFLOW_EDGE_INVALID",
            StatusCode::WorkflowConditionEdgeInvalid => "WORKFLOW_CONDITION_EDGE_INVALID",
            StatusCode::WorkflowComponentSchemaInvalid => "WORKFLOW_COMPONENT_SCHEMA_INVALID",
            StatusCode::WorkflowStreamEdgeInvalid => "WORKFLOW_STREAM_EDGE_INVALID",
            StatusCode::WorkflowExecuteInputInvalid => "WORKFLOW_EXECUTE_INPUT_INVALID",
            StatusCode::WorkflowExecuteSessionInvalid => "WORKFLOW_EXECUTE_SESSION_INVALID",
            StatusCode::WorkflowCompileError => "WORKFLOW_COMPILE_ERROR",
            StatusCode::WorkflowExecutionTimeout => "WORKFLOW_EXECUTION_TIMEOUT",
            StatusCode::WorkflowExecutionError => "WORKFLOW_EXECUTION_ERROR",
            StatusCode::WorkflowInnerOrchestrationError => "WORKFLOW_INNER_ORCHESTRATION_ERROR",
            StatusCode::WorkflowComponentExecutionError => "WORKFLOW_COMPONENT_EXECUTION_ERROR",
            StatusCode::ComponentEndParamInvalid => "COMPONENT_END_PARAM_INVALID",
            StatusCode::ComponentBranchParamInvalid => "COMPONENT_BRANCH_PARAM_INVALID",
            StatusCode::ComponentBranchExecutionError => "COMPONENT_BRANCH_EXECUTION_ERROR",
            StatusCode::ExpressionSyntaxError => "EXPRESSION_SYNTAX_ERROR",
            StatusCode::ExpressionEvalError => "EXPRESSION_EVAL_ERROR",
            StatusCode::ArrayConditionError => "ARRAY_CONDITION_ERROR",
            StatusCode::NumberConditionError => "NUMBER_CONDITION_ERROR",
            StatusCode::ComponentLoopGroupParamInvalid => "COMPONENT_LOOP_GROUP_PARAM_INVALID",
            StatusCode::ComponentLoopSetVarParamInvalid => "COMPONENT_LOOP_SET_VAR_PARAM_INVALID",
            StatusCode::ComponentLoopExecutionError => "COMPONENT_LOOP_EXECUTION_ERROR",
            StatusCode::ComponentLoopConditionExecutionError => {
                "COMPONENT_LOOP_CONDITION_EXECUTION_ERROR"
            }
            StatusCode::ComponentLoopBreakExecutionError => "COMPONENT_LOOP_BREAK_EXECUTION_ERROR",
            StatusCode::ComponentLoopSetVarExecutionError => {
                "COMPONENT_LOOP_SET_VAR_EXECUTION_ERROR"
            }
            StatusCode::ComponentSubWorkflowParamInvalid => "COMPONENT_SUB_WORKFLOW_PARAM_INVALID",
            StatusCode::ComponentLlmTemplateConfigError => "COMPONENT_LLM_TEMPLATE_CONFIG_ERROR",
            StatusCode::ComponentLlmResponseConfigInvalid => {
                "COMPONENT_LLM_RESPONSE_CONFIG_INVALID"
            }
            StatusCode::ComponentLlmConfigError => "COMPONENT_LLM_CONFIG_ERROR",
            StatusCode::ComponentLlmInvokeCallFailed => "COMPONENT_LLM_INVOKE_CALL_FAILED",
            StatusCode::ComponentLlmExecutionProcessError => {
                "COMPONENT_LLM_EXECUTION_PROCESS_ERROR"
            }
            StatusCode::ComponentLlmInitFailed => "COMPONENT_LLM_INIT_FAILED",
            StatusCode::ComponentLlmTemplateProcessError => "COMPONENT_LLM_TEMPLATE_PROCESS_ERROR",
            StatusCode::ComponentLlmConfigInvalid => "COMPONENT_LLM_CONFIG_INVALID",
            StatusCode::ComponentIntentDetectionInputParamError => {
                "COMPONENT_INTENT_DETECTION_INPUT_PARAM_ERROR"
            }
            StatusCode::ComponentIntentDetectionLlmInitFailed => {
                "COMPONENT_INTENT_DETECTION_LLM_INIT_FAILED"
            }
            StatusCode::ComponentIntentDetectionInvokeCallFailed => {
                "COMPONENT_INTENT_DETECTION_INVOKE_CALL_FAILED"
            }
            StatusCode::ComponentQuestionerInputParamError => {
                "COMPONENT_QUESTIONER_INPUT_PARAM_ERROR"
            }
            StatusCode::ComponentQuestionerConfigError => "COMPONENT_QUESTIONER_CONFIG_ERROR",
            StatusCode::ComponentQuestionerInputInvalid => "COMPONENT_QUESTIONER_INPUT_INVALID",
            StatusCode::ComponentQuestionerStateInitFailed => {
                "COMPONENT_QUESTIONER_STATE_INIT_FAILED"
            }
            StatusCode::ComponentQuestionerRuntimeError => "COMPONENT_QUESTIONER_RUNTIME_ERROR",
            StatusCode::ComponentQuestionerInvokeCallFailed => {
                "COMPONENT_QUESTIONER_INVOKE_CALL_FAILED"
            }
            StatusCode::ComponentQuestionerExecutionProcessError => {
                "COMPONENT_QUESTIONER_EXECUTION_PROCESS_ERROR"
            }
            StatusCode::ComponentToolExecutionError => "COMPONENT_TOOL_EXECUTION_ERROR",
            StatusCode::ComponentToolInputParamError => "COMPONENT_TOOL_INPUT_PARAM_ERROR",
            StatusCode::ComponentToolInitFailed => "COMPONENT_TOOL_INIT_FAILED",
            StatusCode::ComponentKnowledgeRetrievalInputParamError => {
                "COMPONENT_KNOWLEDGE_RETRIEVAL_INPUT_PARAM_ERROR"
            }
            StatusCode::ComponentKnowledgeRetrievalInvokeCallFailed => {
                "COMPONENT_KNOWLEDGE_RETRIEVAL_INVOKE_CALL_FAILED"
            }
            StatusCode::ComponentKnowledgeRetrievalEmbedModelInitError => {
                "COMPONENT_KNOWLEDGE_RETRIEVAL_EMBED_MODEL_INIT_ERROR"
            }
            StatusCode::ComponentKnowledgeRetrievalLlmModelInitError => {
                "COMPONENT_KNOWLEDGE_RETRIEVAL_LLM_MODEL_INIT_ERROR"
            }
            StatusCode::ComponentMemoryWriteInputParamError => {
                "COMPONENT_MEMORY_WRITE_INPUT_PARAM_ERROR"
            }
            StatusCode::ComponentMemoryWriteInvokeCallFailed => {
                "COMPONENT_MEMORY_WRITE_INVOKE_CALL_FAILED"
            }
            StatusCode::ComponentMemoryRetrievalInputParamError => {
                "COMPONENT_MEMORY_RETRIEVAL_INPUT_PARAM_ERROR"
            }
            StatusCode::ComponentMemoryRetrievalInvokeCallFailed => {
                "COMPONENT_MEMORY_RETRIEVAL_INVOKE_CALL_FAILED"
            }
            StatusCode::AgentToolNotFound => "AGENT_TOOL_NOT_FOUND",
            StatusCode::AgentToolExecutionError => "AGENT_TOOL_EXECUTION_ERROR",
            StatusCode::AgentTaskNotSupport => "AGENT_TASK_NOT_SUPPORT",
            StatusCode::AgentWorkflowExecutionError => "AGENT_WORKFLOW_EXECUTION_ERROR",
            StatusCode::AgentPromptParamError => "AGENT_PROMPT_PARAM_ERROR",
            StatusCode::AgentControllerInvokeCallFailed => "AGENT_CONTROLLER_INVOKE_CALL_FAILED",
            StatusCode::AgentSubTaskTypeNotSupport => "AGENT_SUB_TASK_TYPE_NOT_SUPPORT",
            StatusCode::AgentControllerUserInputProcessError => {
                "AGENT_CONTROLLER_USER_INPUT_PROCESS_ERROR"
            }
            StatusCode::AgentControllerRuntimeError => "AGENT_CONTROLLER_RUNTIME_ERROR",
            StatusCode::AgentControllerExecutionCallFailed => {
                "AGENT_CONTROLLER_EXECUTION_CALL_FAILED"
            }
            StatusCode::AgentControllerToolExecutionProcessError => {
                "AGENT_CONTROLLER_TOOL_EXECUTION_PROCESS_ERROR"
            }
            StatusCode::AgentControllerTaskParamError => "AGENT_CONTROLLER_TASK_PARAM_ERROR",
            StatusCode::AgentControllerIntentParamError => "AGENT_CONTROLLER_INTENT_PARAM_ERROR",
            StatusCode::AgentControllerTaskExecutionError => {
                "AGENT_CONTROLLER_TASK_EXECUTION_ERROR"
            }
            StatusCode::AgentControllerEventHandlerError => "AGENT_CONTROLLER_EVENT_HANDLER_ERROR",
            StatusCode::AgentControllerEventQueueError => "AGENT_CONTROLLER_EVENT_QUEUE_ERROR",
            StatusCode::RunnerError => "RUNNER_ERROR",
            StatusCode::RunnerTerminationError => "RUNNER_TERMINATION_ERROR",
            StatusCode::RunnerRunAgentError => "RUNNER_RUN_AGENT_ERROR",
            StatusCode::RemoteAgentExecutionTimeout => "REMOTE_AGENT_EXECUTION_TIMEOUT",
            StatusCode::RemoteAgentExecutionError => "REMOTE_AGENT_EXECUTION_ERROR",
            StatusCode::RemoteAgentResponseProcessError => "REMOTE_AGENT_RESPONSE_PROCESS_ERROR",
            StatusCode::MessageQueueInitiationError => "MESSAGE_QUEUE_INITIATION_ERROR",
            StatusCode::MessageQueueTopicSubscriptionError => {
                "MESSAGE_QUEUE_TOPIC_SUBSCRIPTION_ERROR"
            }
            StatusCode::MessageQueueTopicMessageProductionError => {
                "MESSAGE_QUEUE_TOPIC_MESSAGE_PRODUCTION_ERROR"
            }
            StatusCode::MessageQueueMessageConsumeError => "MESSAGE_QUEUE_MESSAGE_CONSUME_ERROR",
            StatusCode::MessageQueueMessageProcessExecutionError => {
                "MESSAGE_QUEUE_MESSAGE_PROCESS_EXECUTION_ERROR"
            }
            StatusCode::DistMessageQueueClientStartError => "DIST_MESSAGE_QUEUE_CLIENT_START_ERROR",
            StatusCode::ResourceIdValueInvalid => "RESOURCE_ID_VALUE_INVALID",
            StatusCode::ResourceTagValueInvalid => "RESOURCE_TAG_VALUE_INVALID",
            StatusCode::ResourceCardValueInvalid => "RESOURCE_CARD_VALUE_INVALID",
            StatusCode::ResourceProviderInvalid => "RESOURCE_PROVIDER_INVALID",
            StatusCode::ResourceValueInvalid => "RESOURCE_VALUE_INVALID",
            StatusCode::ResourceAddError => "RESOURCE_ADD_ERROR",
            StatusCode::ResourceTagRemoveTagError => "RESOURCE_TAG_REMOVE_TAG_ERROR",
            StatusCode::ResourceTagAddResourceTagError => "RESOURCE_TAG_ADD_RESOURCE_TAG_ERROR",
            StatusCode::ResourceTagRemoveResourceTagError => {
                "RESOURCE_TAG_REMOVE_RESOURCE_TAG_ERROR"
            }
            StatusCode::ResourceTagReplaceResourceTagError => {
                "RESOURCE_TAG_REPLACE_RESOURCE_TAG_ERROR"
            }
            StatusCode::ResourceTagFindResourceError => "RESOURCE_TAG_FIND_RESOURCE_ERROR",
            StatusCode::ResourceMcpServerParamInvalid => "RESOURCE_MCP_SERVER_PARAM_INVALID",
            StatusCode::ResourceMcpServerConnectionError => "RESOURCE_MCP_SERVER_CONNECTION_ERROR",
            StatusCode::ResourceMcpServerAddError => "RESOURCE_MCP_SERVER_ADD_ERROR",
            StatusCode::ResourceMcpServerRefreshError => "RESOURCE_MCP_SERVER_REFRESH_ERROR",
            StatusCode::ResourceMcpServerRemoveError => "RESOURCE_MCP_SERVER_REMOVE_ERROR",
            StatusCode::ResourceMcpToolGetError => "RESOURCE_MCP_TOOL_GET_ERROR",
            StatusCode::SessionError => "SESSION_ERROR",
            StatusCode::SessionNotFoundError => "SESSION_NOT_FOUND_ERROR",
            StatusCode::CompSessionInteractError => "COMP_SESSION_INTERACT_ERROR",
            StatusCode::InteractionInputInvalid => "INTERACTION_INPUT_INVALID",
            StatusCode::CheckpointerPostWorkflowExecutionError => {
                "CHECKPOINTER_POST_WORKFLOW_EXECUTION_ERROR"
            }
            StatusCode::CheckpointerPreWorkflowExecutionError => {
                "CHECKPOINTER_PRE_WORKFLOW_EXECUTION_ERROR"
            }
            StatusCode::CheckpointerInterruptAgentError => "CHECKPOINTER_INTERRUPT_AGENT_ERROR",
            StatusCode::CheckpointerPostAgentExecutionError => {
                "CHECKPOINTER_POST_AGENT_EXECUTION_ERROR"
            }
            StatusCode::CheckpointerConfigError => "CHECKPOINTER_CONFIG_ERROR",
            StatusCode::StreamWriterManagerAddWriterError => {
                "STREAM_WRITER_MANAGER_ADD_WRITER_ERROR"
            }
            StatusCode::StreamWriterManagerRemoveWriterError => {
                "STREAM_WRITER_MANAGER_REMOVE_WRITER_ERROR"
            }
            StatusCode::StreamWriterWriteStreamValidationError => {
                "STREAM_WRITER_WRITE_STREAM_VALIDATION_ERROR"
            }
            StatusCode::StreamWriterWriteStreamError => "STREAM_WRITER_WRITE_STREAM_ERROR",
            StatusCode::StreamOutputFirstChunkIntervalTimeout => {
                "STREAM_OUTPUT_FIRST_CHUNK_INTERVAL_TIMEOUT"
            }
            StatusCode::StreamOutputChunkIntervalTimeout => "STREAM_OUTPUT_CHUNK_INTERVAL_TIMEOUT",
            StatusCode::TracerWorkflowTraceError => "TRACER_WORKFLOW_TRACE_ERROR",
            StatusCode::TracerAgentTraceError => "TRACER_AGENT_TRACE_ERROR",
            StatusCode::GraphStateCommitError => "GRAPH_STATE_COMMIT_ERROR",
            StatusCode::DrawableGraphStartNodeInvalid => "DRAWABLE_GRAPH_START_NODE_INVALID",
            StatusCode::DrawableGraphEndNodeInvalid => "DRAWABLE_GRAPH_END_NODE_INVALID",
            StatusCode::DrawableGraphBreakNodeInvalid => "DRAWABLE_GRAPH_BREAK_NODE_INVALID",
            StatusCode::DrawableGraphToMermaidInvalid => "DRAWABLE_GRAPH_TO_MERMAID_INVALID",
            StatusCode::GraphStreamActorExecutionError => "GRAPH_STREAM_ACTOR_EXECUTION_ERROR",
            StatusCode::GraphVertexExecutionError => "GRAPH_VERTEX_EXECUTION_ERROR",
            StatusCode::GraphVertexStreamCallTimeout => "GRAPH_VERTEX_STREAM_CALL_TIMEOUT",
            StatusCode::GraphVertexStreamCallError => "GRAPH_VERTEX_STREAM_CALL_ERROR",
            StatusCode::PregelGraphNodeIdInvalid => "PREGEL_GRAPH_NODE_ID_INVALID",
            StatusCode::PregelGraphNodeInvalid => "PREGEL_GRAPH_NODE_INVALID",
            StatusCode::PregelGraphEdgeInvalid => "PREGEL_GRAPH_EDGE_INVALID",
            StatusCode::PregelGraphConditionEdgeInvalid => "PREGEL_GRAPH_CONDITION_EDGE_INVALID",
            StatusCode::PregelGraphSuperStepExecutionError => "PREGEL_GRAPH_SUPER_STEP_EXECUTION_ERROR",
            StatusCode::AgentGroupAddRuntimeError => "AGENT_GROUP_ADD_RUNTIME_ERROR",
            StatusCode::AgentGroupCreateRuntimeError => "AGENT_GROUP_CREATE_RUNTIME_ERROR",
            StatusCode::AgentGroupExecutionError => "AGENT_GROUP_EXECUTION_ERROR",
            StatusCode::AgentGroupAgentNotFound => "AGENT_GROUP_AGENT_NOT_FOUND",
            StatusCode::AgentGroupConfigInvalid => "AGENT_GROUP_CONFIG_INVALID",
            StatusCode::AgentGroupBusyInvalid => "AGENT_GROUP_BUSY_INVALID",
            StatusCode::AgentGroupStateInvalid => "AGENT_GROUP_STATE_INVALID",
            StatusCode::ContextEngineError => "CONTEXT_ENGINE_ERROR",
            StatusCode::ContextMessageProcessError => "CONTEXT_MESSAGE_PROCESS_ERROR",
            StatusCode::ContextExecutionError => "CONTEXT_EXECUTION_ERROR",
            StatusCode::ContextMessageInvalid => "CONTEXT_MESSAGE_INVALID",
            StatusCode::RetrievalEmbeddingInputInvalid => "RETRIEVAL_EMBEDDING_INPUT_INVALID",
            StatusCode::RetrievalEmbeddingModelNotFound => "RETRIEVAL_EMBEDDING_MODEL_NOT_FOUND",
            StatusCode::RetrievalEmbeddingCallFailed => "RETRIEVAL_EMBEDDING_CALL_FAILED",
            StatusCode::RetrievalEmbeddingResponseInvalid => "RETRIEVAL_EMBEDDING_RESPONSE_INVALID",
            StatusCode::RetrievalEmbeddingRequestCallFailed => {
                "RETRIEVAL_EMBEDDING_REQUEST_CALL_FAILED"
            }
            StatusCode::RetrievalEmbeddingUnreachableCallFailed => {
                "RETRIEVAL_EMBEDDING_UNREACHABLE_CALL_FAILED"
            }
            StatusCode::RetrievalEmbeddingCallbackInvalid => "RETRIEVAL_EMBEDDING_CALLBACK_INVALID",
            StatusCode::RetrievalIndexingChunkSizeInvalid => {
                "RETRIEVAL_INDEXING_CHUNK_SIZE_INVALID"
            }
            StatusCode::RetrievalIndexingChunkOverlapInvalid => {
                "RETRIEVAL_INDEXING_CHUNK_OVERLAP_INVALID"
            }
            StatusCode::RetrievalIndexingTokenizerProcessError => {
                "RETRIEVAL_INDEXING_TOKENIZER_PROCESS_ERROR"
            }
            StatusCode::RetrievalIndexingFileNotFound => "RETRIEVAL_INDEXING_FILE_NOT_FOUND",
            StatusCode::RetrievalIndexingFormatNotSupport => {
                "RETRIEVAL_INDEXING_FORMAT_NOT_SUPPORT"
            }
            StatusCode::RetrievalIndexingEmbedModelNotFound => {
                "RETRIEVAL_INDEXING_EMBED_MODEL_NOT_FOUND"
            }
            StatusCode::RetrievalIndexingDimensionNotFound => {
                "RETRIEVAL_INDEXING_DIMENSION_NOT_FOUND"
            }
            StatusCode::RetrievalIndexingPathNotFound => "RETRIEVAL_INDEXING_PATH_NOT_FOUND",
            StatusCode::RetrievalIndexingAddDocRuntimeError => {
                "RETRIEVAL_INDEXING_ADD_DOC_RUNTIME_ERROR"
            }
            StatusCode::RetrievalIndexingVectorFieldInvalid => {
                "RETRIEVAL_INDEXING_VECTOR_FIELD_INVALID"
            }
            StatusCode::RetrievalIndexingFetchError => "RETRIEVAL_INDEXING_FETCH_ERROR",
            StatusCode::RetrievalRetrieverModeNotSupport => "RETRIEVAL_RETRIEVER_MODE_NOT_SUPPORT",
            StatusCode::RetrievalRetrieverScoreThresholdInvalid => {
                "RETRIEVAL_RETRIEVER_SCORE_THRESHOLD_INVALID"
            }
            StatusCode::RetrievalRetrieverEmbedModelNotFound => {
                "RETRIEVAL_RETRIEVER_EMBED_MODEL_NOT_FOUND"
            }
            StatusCode::RetrievalRetrieverIndexTypeNotSupport => {
                "RETRIEVAL_RETRIEVER_INDEX_TYPE_NOT_SUPPORT"
            }
            StatusCode::RetrievalRetrieverModeInvalid => "RETRIEVAL_RETRIEVER_MODE_INVALID",
            StatusCode::RetrievalRetrieverCapabilityNotSupport => {
                "RETRIEVAL_RETRIEVER_CAPABILITY_NOT_SUPPORT"
            }
            StatusCode::RetrievalRetrieverVectorStoreNotFound => {
                "RETRIEVAL_RETRIEVER_VECTOR_STORE_NOT_FOUND"
            }
            StatusCode::RetrievalRetrieverCollectionNotFound => {
                "RETRIEVAL_RETRIEVER_COLLECTION_NOT_FOUND"
            }
            StatusCode::RetrievalRetrieverGraphRetrieverNotFound => {
                "RETRIEVAL_RETRIEVER_GRAPH_RETRIEVER_NOT_FOUND"
            }
            StatusCode::RetrievalRetrieverLlmClientNotFound => {
                "RETRIEVAL_RETRIEVER_LLM_CLIENT_NOT_FOUND"
            }
            StatusCode::RetrievalRetrieverTopKNotFound => "RETRIEVAL_RETRIEVER_TOP_K_NOT_FOUND",
            StatusCode::RetrievalUtilsConfigFileNotFound => "RETRIEVAL_UTILS_CONFIG_FILE_NOT_FOUND",
            StatusCode::RetrievalUtilsPyyamlNotFound => "RETRIEVAL_UTILS_PYYAML_NOT_FOUND",
            StatusCode::RetrievalUtilsConfigFormatNotSupport => {
                "RETRIEVAL_UTILS_CONFIG_FORMAT_NOT_SUPPORT"
            }
            StatusCode::RetrievalUtilsConfigNotFound => "RETRIEVAL_UTILS_CONFIG_NOT_FOUND",
            StatusCode::RetrievalUtilsConfigProcessError => "RETRIEVAL_UTILS_CONFIG_PROCESS_ERROR",
            StatusCode::RetrievalVectorStorePathNotFound => "RETRIEVAL_VECTOR_STORE_PATH_NOT_FOUND",
            StatusCode::RetrievalVectorStoreQueryInvalid => "RETRIEVAL_VECTOR_STORE_QUERY_INVALID",
            StatusCode::RetrievalKbParserNotFound => "RETRIEVAL_KB_PARSER_NOT_FOUND",
            StatusCode::RetrievalKbChunkerNotFound => "RETRIEVAL_KB_CHUNKER_NOT_FOUND",
            StatusCode::RetrievalKbIndexManagerNotFound => "RETRIEVAL_KB_INDEX_MANAGER_NOT_FOUND",
            StatusCode::RetrievalKbVectorStoreNotFound => "RETRIEVAL_KB_VECTOR_STORE_NOT_FOUND",
            StatusCode::RetrievalKbIndexBuildExecutionError => {
                "RETRIEVAL_KB_INDEX_BUILD_EXECUTION_ERROR"
            }
            StatusCode::RetrievalKbChunkIndexBuildExecutionError => {
                "RETRIEVAL_KB_CHUNK_INDEX_BUILD_EXECUTION_ERROR"
            }
            StatusCode::RetrievalKbTripleIndexBuildExecutionError => {
                "RETRIEVAL_KB_TRIPLE_INDEX_BUILD_EXECUTION_ERROR"
            }
            StatusCode::RetrievalKbTripleExtractionProcessError => {
                "RETRIEVAL_KB_TRIPLE_EXTRACTION_PROCESS_ERROR"
            }
            StatusCode::RetrievalKbDatabaseConfigInvalid => "RETRIEVAL_KB_DATABASE_CONFIG_INVALID",
            StatusCode::RetrievalRerankerRequestCallFailed => {
                "RETRIEVAL_RERANKER_REQUEST_CALL_FAILED"
            }
            StatusCode::RetrievalRerankerUnreachableCallFailed => {
                "RETRIEVAL_RERANKER_UNREACHABLE_CALL_FAILED"
            }
            StatusCode::RetrievalRerankerInputInvalid => "RETRIEVAL_RERANKER_INPUT_INVALID",
            StatusCode::RetrievalQueryRewriterInputInvalid => {
                "RETRIEVAL_QUERY_REWRITER_INPUT_INVALID"
            }
            StatusCode::RetrievalQueryRewriterLlmInvokeFailed => {
                "RETRIEVAL_QUERY_REWRITER_LLM_INVOKE_FAILED"
            }
            StatusCode::RetrievalQueryRewriterOutputInvalid => {
                "RETRIEVAL_QUERY_REWRITER_OUTPUT_INVALID"
            }
            StatusCode::RetrievalQueryRewriterPromptNotFound => {
                "RETRIEVAL_QUERY_REWRITER_PROMPT_NOT_FOUND"
            }
            StatusCode::MemoryRegisterStoreExecutionError => {
                "MEMORY_REGISTER_STORE_EXECUTION_ERROR"
            }
            StatusCode::MemorySetConfigExecutionError => "MEMORY_SET_CONFIG_EXECUTION_ERROR",
            StatusCode::MemoryAddMemoryExecutionError => "MEMORY_ADD_MEMORY_EXECUTION_ERROR",
            StatusCode::MemoryDeleteMemoryExecutionError => "MEMORY_DELETE_MEMORY_EXECUTION_ERROR",
            StatusCode::MemoryUpdateMemoryExecutionError => "MEMORY_UPDATE_MEMORY_EXECUTION_ERROR",
            StatusCode::MemoryGetMemoryExecutionError => "MEMORY_GET_MEMORY_EXECUTION_ERROR",
            StatusCode::MemoryStoreInitFailed => "MEMORY_STORE_INIT_FAILED",
            StatusCode::MemoryConnectStoreExecutionError => "MEMORY_CONNECT_STORE_EXECUTION_ERROR",
            StatusCode::MemoryStoreValidationInvalid => "MEMORY_STORE_VALIDATION_INVALID",
            StatusCode::MemoryMigrateMemoryExecutionError => {
                "MEMORY_MIGRATE_MEMORY_EXECUTION_ERROR"
            }
            StatusCode::MemoryRegisterOperationValidationInvalid => {
                "MEMORY_REGISTER_OPERATION_VALIDATION_INVALID"
            }
            StatusCode::MemoryInitError => "MEMORY_INIT_ERROR",
            StatusCode::MemoryGraphLanguageInvalid => "MEMORY_GRAPH_LANGUAGE_INVALID",
            StatusCode::MemoryGraphEmbeddingCallFailed => "MEMORY_GRAPH_EMBEDDING_CALL_FAILED",
            StatusCode::MemoryGraphEmbedModelNotFound => "MEMORY_GRAPH_EMBED_MODEL_NOT_FOUND",
            StatusCode::MemoryGraphInvokeLlmFailed => "MEMORY_GRAPH_INVOKE_LLM_FAILED",
            StatusCode::MemoryGraphPromptFilesMissing => "MEMORY_GRAPH_PROMPT_FILES_MISSING",
            StatusCode::ToolchainAgentParamError => "TOOLCHAIN_AGENT_PARAM_ERROR",
            StatusCode::ToolchainOptimizerBackwardExecutionError => {
                "TOOLCHAIN_OPTIMIZER_BACKWARD_EXECUTION_ERROR"
            }
            StatusCode::ToolchainOptimizerUpdateExecutionError => {
                "TOOLCHAIN_OPTIMIZER_UPDATE_EXECUTION_ERROR"
            }
            StatusCode::ToolchainOptimizerParamError => "TOOLCHAIN_OPTIMIZER_PARAM_ERROR",
            StatusCode::ToolchainEvaluatorExecutionError => "TOOLCHAIN_EVALUATOR_EXECUTION_ERROR",
            StatusCode::ToolchainTrainerExecutionError => "TOOLCHAIN_TRAINER_EXECUTION_ERROR",
            StatusCode::AgentRlRewardNameInvalid => "AGENT_RL_REWARD_NAME_INVALID",
            StatusCode::AgentRlRewardNotFound => "AGENT_RL_REWARD_NOT_FOUND",
            StatusCode::ToolchainMetaTemplateExecutionError => {
                "TOOLCHAIN_META_TEMPLATE_EXECUTION_ERROR"
            }
            StatusCode::ToolchainFeedbackTemplateExecutionError => {
                "TOOLCHAIN_FEEDBACK_TEMPLATE_EXECUTION_ERROR"
            }
            StatusCode::ToolchainBadCaseTemplateExecutionError => {
                "TOOLCHAIN_BAD_CASE_TEMPLATE_EXECUTION_ERROR"
            }
            StatusCode::PromptAssemblerVariableInitFailed => {
                "PROMPT_ASSEMBLER_VARIABLE_INIT_FAILED"
            }
            StatusCode::PromptAssemblerTemplateParamError => {
                "PROMPT_ASSEMBLER_TEMPLATE_PARAM_ERROR"
            }
            StatusCode::PromptTemplateRuntimeError => "PROMPT_TEMPLATE_RUNTIME_ERROR",
            StatusCode::PromptTemplateNotFound => "PROMPT_TEMPLATE_NOT_FOUND",
            StatusCode::PromptTemplateInvalid => "PROMPT_TEMPLATE_INVALID",
            StatusCode::ModelProviderInvalid => "MODEL_PROVIDER_INVALID",
            StatusCode::ModelCallFailed => "MODEL_CALL_FAILED",
            StatusCode::ModelServiceConfigError => "MODEL_SERVICE_CONFIG_ERROR",
            StatusCode::ModelConfigError => "MODEL_CONFIG_ERROR",
            StatusCode::ModelInvokeParamError => "MODEL_INVOKE_PARAM_ERROR",
            StatusCode::ModelClientConfigInvalid => "MODEL_CLIENT_CONFIG_INVALID",
            StatusCode::ToolCardInvalid => "TOOL_CARD_INVALID",
            StatusCode::ToolStreamNotSupported => "TOOL_STREAM_NOT_SUPPORTED",
            StatusCode::ToolInvokeNotSupported => "TOOL_INVOKE_NOT_SUPPORTED",
            StatusCode::ToolExecutionTimeout => "TOOL_EXECUTION_TIMEOUT",
            StatusCode::ToolExecutionError => "TOOL_EXECUTION_ERROR",
            StatusCode::ToolRestfulApiCardConfigInvalid => "TOOL_RESTFUL_API_CARD_CONFIG_INVALID",
            StatusCode::ToolRestfulApiExecutionTimeout => "TOOL_RESTFUL_API_EXECUTION_TIMEOUT",
            StatusCode::ToolRestfulApiResponseSizeExceedLimit => {
                "TOOL_RESTFUL_API_RESPONSE_SIZE_EXCEED_LIMIT"
            }
            StatusCode::ToolRestfulApiResponseError => "TOOL_RESTFUL_API_RESPONSE_ERROR",
            StatusCode::ToolRestfulApiExecutionError => "TOOL_RESTFUL_API_EXECUTION_ERROR",
            StatusCode::ToolRestfulApiResponseProcessError => {
                "TOOL_RESTFUL_API_RESPONSE_PROCESS_ERROR"
            }
            StatusCode::ToolLocalFunctionFuncNotSupported => {
                "TOOL_LOCAL_FUNCTION_FUNC_NOT_SUPPORTED"
            }
            StatusCode::ToolLocalFunctionExecutionError => "TOOL_LOCAL_FUNCTION_EXECUTION_ERROR",
            StatusCode::ToolMcpClientNotSupported => "TOOL_MCP_CLIENT_NOT_SUPPORTED",
            StatusCode::ToolMcpExecutionError => "TOOL_MCP_EXECUTION_ERROR",
            StatusCode::ToolOpenapiClientExecutionError => "TOOL_OPENAPI_CLIENT_EXECUTION_ERROR",
            StatusCode::CommonLogPathInvalid => "COMMON_LOG_PATH_INVALID",
            StatusCode::CommonLogPathInitFailed => "COMMON_LOG_PATH_INIT_FAILED",
            StatusCode::CommonLogConfigProcessError => "COMMON_LOG_CONFIG_PROCESS_ERROR",
            StatusCode::CommonLogConfigInvalid => "COMMON_LOG_CONFIG_INVALID",
            StatusCode::CommonLogExecutionRuntimeError => "COMMON_LOG_EXECUTION_RUNTIME_ERROR",
            StatusCode::StoreVectorSchemaInvalid => "STORE_VECTOR_SCHEMA_INVALID",
            StatusCode::StoreVectorDocInvalid => "STORE_VECTOR_DOC_INVALID",
            StatusCode::StoreVectorCollectionNotFound => "STORE_VECTOR_COLLECTION_NOT_FOUND",
            StatusCode::ConfigError => "CONFIG_ERROR",
            StatusCode::ParamError => "PARAM_ERROR",
            StatusCode::CommonSslContextInitFailed => "COMMON_SSL_CONTEXT_INIT_FAILED",
            StatusCode::CommonUserConfigProcessError => "COMMON_USER_CONFIG_PROCESS_ERROR",
            StatusCode::CommonJsonInputProcessError => "COMMON_JSON_INPUT_PROCESS_ERROR",
            StatusCode::CommonJsonExecutionProcessError => "COMMON_JSON_EXECUTION_PROCESS_ERROR",
            StatusCode::CommonUrlInputInvalid => "COMMON_URL_INPUT_INVALID",
            StatusCode::CommonSslCertInvalid => "COMMON_SSL_CERT_INVALID",
            StatusCode::CommonEncryptionError => "COMMON_ENCRYPTION_ERROR",
            StatusCode::CommonDecryptionError => "COMMON_DECRYPTION_ERROR",
            StatusCode::SchemaValidateInvalid => "SCHEMA_VALIDATE_INVALID",
            StatusCode::SchemaFormatInvalid => "SCHEMA_FORMAT_INVALID",
            StatusCode::GuardrailBlocked => "GUARDRAIL_BLOCKED",
            StatusCode::SysOperationError => "SYS_OPERATION_ERROR",
            StatusCode::SysOperationManagerProcessError => "SYS_OPERATION_MANAGER_PROCESS_ERROR",
            StatusCode::SysOperationCardParamError => "SYS_OPERATION_CARD_PARAM_ERROR",
            StatusCode::SysOperationFsExecutionError => "SYS_OPERATION_FS_EXECUTION_ERROR",
            StatusCode::SysOperationShellExecutionError => "SYS_OPERATION_SHELL_EXECUTION_ERROR",
            StatusCode::SysOperationCodeExecutionError => "SYS_OPERATION_CODE_EXECUTION_ERROR",
            StatusCode::SysOperationRegistryError => "SYS_OPERATION_REGISTRY_ERROR",
        }
    }

    pub fn errmsg(&self) -> &'static str {
        match self {
            StatusCode::Success => "success",
            StatusCode::Error => "error",
            StatusCode::WorkflowComponentIdInvalid => "the component id is invalid for component '{comp_id}', reason='{reason}', workflow='{workflow}'",
            StatusCode::WorkflowComponentAbilityInvalid => "the ability is invalid for component '{comp_id}', ability={ability}, reason='{reason}', workflow='{workflow}'",
            StatusCode::WorkflowEdgeInvalid => "edge is invalid, reason='{reason}', source='{src_cmp_id}', target='{target_cmp_id}', workflow='{workflow}'",
            StatusCode::WorkflowConditionEdgeInvalid => "condition edge is invalid, reason='{reason}'. source='{src_cmp_id}', workflow='{workflow}'",
            StatusCode::WorkflowComponentSchemaInvalid => "component input/output schema is invalid for component '{comp_id}', reason='{reason}', workflow='{workflow}'",
            StatusCode::WorkflowStreamEdgeInvalid => "stream edge is invalid, reason='{reason}', source='{src_cmp_id}', target='{target_cmp_id}', workflow='{workflow}'",
            StatusCode::WorkflowExecuteInputInvalid => "workflow execute input is invalid, inputs='{inputs}', reason='{reason}', workflow='{workflow}'",
            StatusCode::WorkflowExecuteSessionInvalid => "execute session is invalid, reason='{reason}', workflow='{workflow}'",
            StatusCode::WorkflowCompileError => "workflow compilation has error, error='{reason}', workflow={workflow}",
            StatusCode::WorkflowExecutionTimeout => "workflow execution exceeded time limit of {timeout} seconds, workflow='{workflow}'",
            StatusCode::WorkflowExecutionError => "workflow execution has error, error='{reason}', workflow='{workflow}'",
            StatusCode::WorkflowInnerOrchestrationError => "workflow inner orchestration error, error='{reason}'",
            StatusCode::WorkflowComponentExecutionError => "component '{comp}' execute '{ability}' error, reason='{reason}', workflow='{workflow}'",
            StatusCode::ComponentEndParamInvalid => "component end params is invalid, error='{reason}'",
            StatusCode::ComponentBranchParamInvalid => "component branch params is invalid, error='{reason}'",
            StatusCode::ComponentBranchExecutionError => "component branch execution error, error='{reason}'",
            StatusCode::ExpressionSyntaxError => "expression syntax error",
            StatusCode::ExpressionEvalError => "expression evaluation error, reason: {error_msg}",
            StatusCode::ArrayConditionError => "array condition error",
            StatusCode::NumberConditionError => "number condition error, reason: {error_msg}",
            StatusCode::ComponentLoopGroupParamInvalid => "loop group params is invalid, error='{reason}'",
            StatusCode::ComponentLoopSetVarParamInvalid => "loop set_var params invalid, error='{reason}'",
            StatusCode::ComponentLoopExecutionError => "loop execution error, error='{reason}', comp='{comp}'",
            StatusCode::ComponentLoopConditionExecutionError => "loop condition execution error, error='{reason}', comp='{comp}'",
            StatusCode::ComponentLoopBreakExecutionError => "loop break execution error, error='{reason}', comp='{comp}'",
            StatusCode::ComponentLoopSetVarExecutionError => "loop set_var execution error, error='{reason}', comp='{comp}'",
            StatusCode::ComponentSubWorkflowParamInvalid => "component sub_workflow param is invalid, error='{reason}'",
            StatusCode::ComponentLlmTemplateConfigError => "component llm_template config error, reason: {error_msg}",
            StatusCode::ComponentLlmResponseConfigInvalid => "component llm_response_config is invalid, reason: {error_msg}",
            StatusCode::ComponentLlmConfigError => "component llm config error, reason: {error_msg}",
            StatusCode::ComponentLlmInvokeCallFailed => "component llm_invoke call failed, reason: {error_msg}",
            StatusCode::ComponentLlmExecutionProcessError => "component llm_execution process error, reason: {error_msg}",
            StatusCode::ComponentLlmInitFailed => "component llm initialization failed, reason: {error_msg}",
            StatusCode::ComponentLlmTemplateProcessError => "component llm_template process error, reason: {error_msg}",
            StatusCode::ComponentLlmConfigInvalid => "component llm_config is invalid, reason: {error_msg}",
            StatusCode::ComponentIntentDetectionInputParamError => "component intent_detection_input parameter error, reason: {error_msg}",
            StatusCode::ComponentIntentDetectionLlmInitFailed => "component intent_detection_llm initialization failed, reason: {error_msg}",
            StatusCode::ComponentIntentDetectionInvokeCallFailed => "component intent_detection_invoke call failed, reason: {error_msg}",
            StatusCode::ComponentQuestionerInputParamError => "component questioner_input parameter error, reason: {error_msg}",
            StatusCode::ComponentQuestionerConfigError => "component questioner config error, reason: {error_msg}",
            StatusCode::ComponentQuestionerInputInvalid => "component questioner_input is invalid, reason: {error_msg}",
            StatusCode::ComponentQuestionerStateInitFailed => "component questioner_state initialization failed, reason: {error_msg}",
            StatusCode::ComponentQuestionerRuntimeError => "component questioner runtime error, reason: {error_msg}",
            StatusCode::ComponentQuestionerInvokeCallFailed => "component questioner_invoke call failed, reason: {error_msg}",
            StatusCode::ComponentQuestionerExecutionProcessError => "component questioner_execution process error, reason: {error_msg}",
            StatusCode::ComponentToolExecutionError => "component tool execution error, reason: {error_msg}",
            StatusCode::ComponentToolInputParamError => "component tool_input parameter error, reason: {error_msg}",
            StatusCode::ComponentToolInitFailed => "component tool initialization failed, reason: {error_msg}",
            StatusCode::ComponentKnowledgeRetrievalInputParamError => "component knowledge_retrieval_input parameter error, reason: {error_msg}",
            StatusCode::ComponentKnowledgeRetrievalInvokeCallFailed => "component knowledge_retrieval_invoke call failed, reason: {error_msg}",
            StatusCode::ComponentKnowledgeRetrievalEmbedModelInitError => "component knowledge_retrieval_embed_model initialization error, reason: {error_msg}",
            StatusCode::ComponentKnowledgeRetrievalLlmModelInitError => "component knowledge_retrieval_llm_model initialization error, reason: {error_msg}",
            StatusCode::ComponentMemoryWriteInputParamError => "component memory_write_input parameter error, reason: {error_msg}",
            StatusCode::ComponentMemoryWriteInvokeCallFailed => "component memory_write_invoke call failed, reason: {error_msg}",
            StatusCode::ComponentMemoryRetrievalInputParamError => "component memory_retrieval_input parameter error, reason: {error_msg}",
            StatusCode::ComponentMemoryRetrievalInvokeCallFailed => "component memory_retrieval_invoke call failed, reason: {error_msg}",
            StatusCode::AgentToolNotFound => "agent tool not found, reason: {error_msg}",
            StatusCode::AgentToolExecutionError => "agent tool execution error, reason: {error_msg}",
            StatusCode::AgentTaskNotSupport => "agent task is not supported, reason: {error_msg}",
            StatusCode::AgentWorkflowExecutionError => "agent workflow execution error, reason: {error_msg}",
            StatusCode::AgentPromptParamError => "agent prompt parameter error, reason: {error_msg}",
            StatusCode::AgentControllerInvokeCallFailed => "agent controller_invoke call failed, reason: {error_msg}",
            StatusCode::AgentSubTaskTypeNotSupport => "agent sub_task_type is not supported, reason: {error_msg}",
            StatusCode::AgentControllerUserInputProcessError => "agent controller_user_input process error, reason: {error_msg}",
            StatusCode::AgentControllerRuntimeError => "agent controller runtime error, reason: {error_msg}",
            StatusCode::AgentControllerExecutionCallFailed => "agent controller_execution call failed, reason: {error_msg}",
            StatusCode::AgentControllerToolExecutionProcessError => "agent controller_tool_execution process error, reason: {error_msg}",
            StatusCode::AgentControllerTaskParamError => "controller task parameter error, reason: {error_msg}",
            StatusCode::AgentControllerIntentParamError => "controller intention parameter error, reason: {error_msg}",
            StatusCode::AgentControllerTaskExecutionError => "controller task execution error, reason: {error_msg}",
            StatusCode::AgentControllerEventHandlerError => "controller event handler error, reason: {error_msg}",
            StatusCode::AgentControllerEventQueueError => "agent controller event queue execution error, reason: {error_msg}",
            StatusCode::RunnerError => "runner error",
            StatusCode::RunnerTerminationError => "runner is already terminate",
            StatusCode::RunnerRunAgentError => "runner run agent '{agent}' failed, error='{reason}'",
            StatusCode::RemoteAgentExecutionTimeout => "remote agent '{agent_id}' execute exceed {timeout} seconds",
            StatusCode::RemoteAgentExecutionError => "remote agent '{agent_id}' execute error, error='{reason}'",
            StatusCode::RemoteAgentResponseProcessError => "remote agent request process error, message_id='{message_id}', process_id='{process_id}', response='{code={error_code}', msg='{error_msg}'",
            StatusCode::MessageQueueInitiationError => "init type '{type}' message queue error, error='{reason}'",
            StatusCode::MessageQueueTopicSubscriptionError => "subscribe topic error, topic='{topic}', error='{reason}'",
            StatusCode::MessageQueueTopicMessageProductionError => "produce message error, topic='{topic}', message='{message}', error='{reason}'",
            StatusCode::MessageQueueMessageConsumeError => "consume message error, error='{reason}'",
            StatusCode::MessageQueueMessageProcessExecutionError => "process message error, error='{reason}'",
            StatusCode::DistMessageQueueClientStartError => "distribute message queue client start error, error='{reason}'",
            StatusCode::ResourceIdValueInvalid => "{resource_type} id is invalid, reason='{reason}'",
            StatusCode::ResourceTagValueInvalid => "tag is invalid, tag={tag}, reason='{reason}'",
            StatusCode::ResourceCardValueInvalid => "{resource_type} card is invalid, reason='{reason}'",
            StatusCode::ResourceProviderInvalid => "{resource_type} provider is invalid, reason='{reason}'",
            StatusCode::ResourceValueInvalid => "{resource_type} value is invalid, reason='{reason}'",
            StatusCode::ResourceAddError => "resource add failed, card='{card}', error='{reason}'",
            StatusCode::ResourceTagRemoveTagError => "tag is invalid, tag='{tag}', error='{reason}'",
            StatusCode::ResourceTagAddResourceTagError => "add tag failed, resource_id='{resource_id}', tag='{tag}', error='{reason}'",
            StatusCode::ResourceTagRemoveResourceTagError => "remove resource tag failed, resource_id='{resource_id}', tags='{tags}', error='{reason}'",
            StatusCode::ResourceTagReplaceResourceTagError => "isReplace resource tag failed, resource_id='{resource_id}', tags='{tags}', error='{reason}'",
            StatusCode::ResourceTagFindResourceError => "isReplace resource tag failed, resource_id='{resource_id}', tags='{tags}', error='{reason}'",
            StatusCode::ResourceMcpServerParamInvalid => "server param is invalid, server_config='{server_config}', error='{reason}'",
            StatusCode::ResourceMcpServerConnectionError => "mcp server connect failed, server_config={server_config}, error='{reason}'",
            StatusCode::ResourceMcpServerAddError => "mcp server add failed, server_config={server_config}, error='{reason}'",
            StatusCode::ResourceMcpServerRefreshError => "mcp server refresh failed, server_id={server_id}, error='{reason}'",
            StatusCode::ResourceMcpServerRemoveError => "mcp server remove failed, server_id={server_id}, error='{reason}'",
            StatusCode::ResourceMcpToolGetError => "mcp server tool get failed, server_id={server_id}, error='{reason}'",
            StatusCode::SessionError => "session error",
            StatusCode::SessionNotFoundError => "session not found",
            StatusCode::CompSessionInteractError => "interact is not support, error='{reason}', comp_id={comp_id}, workflow={workflow}",
            StatusCode::InteractionInputInvalid => "interaction input is invalid, reason={reason}",
            StatusCode::CheckpointerPostWorkflowExecutionError => "post workflow execute error, session_id={session_id}, workflow={workflow}, error='{reason}'",
            StatusCode::CheckpointerPreWorkflowExecutionError => "pre workflow execute error, session_id={session_id}, workflow={workflow}, error='{reason}'",
            StatusCode::CheckpointerInterruptAgentError => "interrupt agent execute error, session_id={session_id}, agent={agent}, error='{reason}'",
            StatusCode::CheckpointerPostAgentExecutionError => "post agent execute error, session_id={session_id}, agent={agent}, error='{reason}'",
            StatusCode::CheckpointerConfigError => "checkpointer config error, session_id={session_id}, error='{reason}'",
            StatusCode::StreamWriterManagerAddWriterError => "add new stream writer error, mode={mode}, error='{reason}'",
            StatusCode::StreamWriterManagerRemoveWriterError => "remove stream writer error, mode={mode}, error='{reason}'",
            StatusCode::StreamWriterWriteStreamValidationError => "writer stream data validate error, stream_type={schema_type}, stream_data={stream_data}, error='{reason}'",
            StatusCode::StreamWriterWriteStreamError => "writer stream data error, stream_data={stream_data}, error='{reason}'",
            StatusCode::StreamOutputFirstChunkIntervalTimeout => "stream output first stream chunk timeout, timeout={timeout}s, error='{reason}'",
            StatusCode::StreamOutputChunkIntervalTimeout => "stream output next stream chunk timeout, interval_timeout={timeout}s, error='{reason}'",
            StatusCode::TracerWorkflowTraceError => "trace workflow error, error='{reason}'",
            StatusCode::TracerAgentTraceError => "trace agent error, error='{reason}'",
            StatusCode::GraphStateCommitError => "graph commit state error, error='{reason}'",
            StatusCode::DrawableGraphStartNodeInvalid => "drawable_graph start node is invalid, node={node_id}, reason={reason}",
            StatusCode::DrawableGraphEndNodeInvalid => "drawable_graph end node is invalid, node={node_id}, reason={reason}",
            StatusCode::DrawableGraphBreakNodeInvalid => "drawable_graph break node is invalid, node={node_id}, reason={reason}",
            StatusCode::DrawableGraphToMermaidInvalid => "drawable_graph to_mermaid error, reason={reason}",
            StatusCode::GraphStreamActorExecutionError => "actor manager execute error, error='{reason}'",
            StatusCode::GraphVertexExecutionError => "vertex execute error, error='{reason}', node_id={node_id}",
            StatusCode::GraphVertexStreamCallTimeout => "vertex stream timeout, timeout={timeout}, node_id={node_id}",
            StatusCode::GraphVertexStreamCallError => "vertex stream call error, error='{reason}', node_id={node_id}",
            StatusCode::PregelGraphNodeIdInvalid => "node id is invalid, node_id={node_id}, error='{reason}'",
            StatusCode::PregelGraphNodeInvalid => "node is invalid, node_id={node_id}, error='{reason}'",
            StatusCode::PregelGraphEdgeInvalid => "edge is invalid, source_id={source_id}, target_id={target_id}, error='{reason}'",
            StatusCode::PregelGraphConditionEdgeInvalid => "condition edge is invalid, source_id={source_id}, error='{reason}'",
            StatusCode::PregelGraphSuperStepExecutionError => "graph super-step failed, step={step}, error='{reason}'",
            StatusCode::AgentGroupAddRuntimeError => "agent group_add runtime error, reason: {error_msg}",
            StatusCode::AgentGroupCreateRuntimeError => "agent group_create runtime error, reason: {error_msg}",
            StatusCode::AgentGroupExecutionError => "agent group execution error, reason: {error_msg}",
            StatusCode::AgentGroupAgentNotFound => "agent group agent not found error, reason: {error_msg}",
            StatusCode::AgentGroupConfigInvalid => "agent group config invalid, reason: {reason}",
            StatusCode::AgentGroupBusyInvalid => {
                "agent group is busy, team='{team_name}', session='{session_id}', reason: {reason}"
            }
            StatusCode::AgentGroupStateInvalid => "agent group state inconsistent, reason: {reason}",
            StatusCode::ContextEngineError => "context engine error",
            StatusCode::ContextMessageProcessError => "context message process error, reason: {error_msg}",
            StatusCode::ContextExecutionError => "context execution execution error, reason: {error_msg}",
            StatusCode::ContextMessageInvalid => "context message is invalid, reason: {error_msg}",
            StatusCode::RetrievalEmbeddingInputInvalid => "retrieval embedding_input is invalid, reason: {error_msg}",
            StatusCode::RetrievalEmbeddingModelNotFound => "retrieval embedding_model not found, reason: {error_msg}",
            StatusCode::RetrievalEmbeddingCallFailed => "retrieval embedding call failed, reason: {error_msg}",
            StatusCode::RetrievalEmbeddingResponseInvalid => "retrieval embedding_response is invalid, reason: {error_msg}",
            StatusCode::RetrievalEmbeddingRequestCallFailed => "retrieval embedding_request call failed, reason: {error_msg}",
            StatusCode::RetrievalEmbeddingUnreachableCallFailed => "retrieval embedding call failed, reason: {error_msg}",
            StatusCode::RetrievalEmbeddingCallbackInvalid => "retrieval embedding_callback is invalid, reason: {error_msg}",
            StatusCode::RetrievalIndexingChunkSizeInvalid => "retrieval indexing_chunk_size is invalid, reason: {error_msg}",
            StatusCode::RetrievalIndexingChunkOverlapInvalid => "retrieval indexing_chunk_overlap is invalid, reason: {error_msg}",
            StatusCode::RetrievalIndexingTokenizerProcessError => "retrieval indexing_tokenizer process error, reason: {error_msg}",
            StatusCode::RetrievalIndexingFileNotFound => "retrieval indexing_file not found, reason: {error_msg}",
            StatusCode::RetrievalIndexingFormatNotSupport => "retrieval indexing_format is not supported, reason: {error_msg}",
            StatusCode::RetrievalIndexingEmbedModelNotFound => "retrieval indexing_embed_model not found, reason: {error_msg}",
            StatusCode::RetrievalIndexingDimensionNotFound => "retrieval indexing_dimension not found, reason: {error_msg}",
            StatusCode::RetrievalIndexingPathNotFound => "retrieval indexing_path not found, reason: {error_msg}",
            StatusCode::RetrievalIndexingAddDocRuntimeError => "retrieval indexing_add_doc runtime error, reason: {error_msg}",
            StatusCode::RetrievalIndexingVectorFieldInvalid => "retrieval indexing_vector_field is invalid, reason: {error_msg}",
            StatusCode::RetrievalIndexingFetchError => "retrieval indexing_fetch has error, reason: {error_msg}",
            StatusCode::RetrievalRetrieverModeNotSupport => "retrieval retriever_mode is not supported, reason: {error_msg}",
            StatusCode::RetrievalRetrieverScoreThresholdInvalid => "retrieval retriever_score_threshold is invalid, reason: {error_msg}",
            StatusCode::RetrievalRetrieverEmbedModelNotFound => "retrieval retriever_embed_model not found, reason: {error_msg}",
            StatusCode::RetrievalRetrieverIndexTypeNotSupport => "retrieval retriever_index_type is not supported, reason: {error_msg}",
            StatusCode::RetrievalRetrieverModeInvalid => "retrieval retriever_mode is invalid, reason: {error_msg}",
            StatusCode::RetrievalRetrieverCapabilityNotSupport => "retrieval retriever_capability is not supported, reason: {error_msg}",
            StatusCode::RetrievalRetrieverVectorStoreNotFound => "retrieval retriever_vector_store not found, reason: {error_msg}",
            StatusCode::RetrievalRetrieverCollectionNotFound => "retrieval retriever_collection not found, reason: {error_msg}",
            StatusCode::RetrievalRetrieverGraphRetrieverNotFound => "retrieval retriever_graph_retriever not found, reason: {error_msg}",
            StatusCode::RetrievalRetrieverLlmClientNotFound => "retrieval retriever_llm_client not found, reason: {error_msg}",
            StatusCode::RetrievalRetrieverTopKNotFound => "retrieval retriever_top_k not found, reason: {error_msg}",
            StatusCode::RetrievalUtilsConfigFileNotFound => "retrieval utils_config_file not found, reason: {error_msg}",
            StatusCode::RetrievalUtilsPyyamlNotFound => "retrieval utils_pyyaml not found, reason: {error_msg}",
            StatusCode::RetrievalUtilsConfigFormatNotSupport => "retrieval utils_config_format is not supported, reason: {error_msg}",
            StatusCode::RetrievalUtilsConfigNotFound => "retrieval utils_config not found, reason: {error_msg}",
            StatusCode::RetrievalUtilsConfigProcessError => "retrieval utils_config process error, reason: {error_msg}",
            StatusCode::RetrievalVectorStorePathNotFound => "retrieval vector_store_path not found, reason: {error_msg}",
            StatusCode::RetrievalVectorStoreQueryInvalid => "retrieval vector_store_query not valid, reason: {error_msg}",
            StatusCode::RetrievalKbParserNotFound => "retrieval kb_parser not found, reason: {error_msg}",
            StatusCode::RetrievalKbChunkerNotFound => "retrieval kb_chunker not found, reason: {error_msg}",
            StatusCode::RetrievalKbIndexManagerNotFound => "retrieval kb_index_manager not found, reason: {error_msg}",
            StatusCode::RetrievalKbVectorStoreNotFound => "retrieval kb_vector_store not found, reason: {error_msg}",
            StatusCode::RetrievalKbIndexBuildExecutionError => "retrieval kb_index_build execution error, reason: {error_msg}",
            StatusCode::RetrievalKbChunkIndexBuildExecutionError => "retrieval kb_chunk_index_build execution error, reason: {error_msg}",
            StatusCode::RetrievalKbTripleIndexBuildExecutionError => "retrieval kb_triple_index_build execution error, reason: {error_msg}",
            StatusCode::RetrievalKbTripleExtractionProcessError => "retrieval kb_triple_extraction process error, reason: {error_msg}",
            StatusCode::RetrievalKbDatabaseConfigInvalid => "retrieval kb_database_config is invalid, reason: {error_msg}",
            StatusCode::RetrievalRerankerRequestCallFailed => "retrieval reranker_request call failed, reason: {error_msg}",
            StatusCode::RetrievalRerankerUnreachableCallFailed => "retrieval reranker call failed, reason: {error_msg}",
            StatusCode::RetrievalRerankerInputInvalid => "retrieval reranker_input is invalid, reason: {error_msg}",
            StatusCode::RetrievalQueryRewriterInputInvalid => "retrieval query_rewriter_input is invalid, reason: {error_msg}",
            StatusCode::RetrievalQueryRewriterLlmInvokeFailed => "retrieval query_rewriter_llm invoke failed, reason: {error_msg}",
            StatusCode::RetrievalQueryRewriterOutputInvalid => "retrieval query_rewriter_output is invalid, reason: {error_msg}",
            StatusCode::RetrievalQueryRewriterPromptNotFound => "retrieval query_rewriter_prompt not found, reason: {error_msg}",
            StatusCode::MemoryRegisterStoreExecutionError => "failed to register {store_type} to memory engine, reason: {error_msg}",
            StatusCode::MemorySetConfigExecutionError => "failed to set {config_type} config, reason: {error_msg}",
            StatusCode::MemoryAddMemoryExecutionError => "failed to add {memory_type} memory, reason: {error_msg}",
            StatusCode::MemoryDeleteMemoryExecutionError => "failed to delete {memory_type} memory, reason: {error_msg}",
            StatusCode::MemoryUpdateMemoryExecutionError => "failed to update {memory_type} memory, reason: {error_msg}",
            StatusCode::MemoryGetMemoryExecutionError => "failed to get {memory_type} memory, reason: {error_msg}",
            StatusCode::MemoryStoreInitFailed => "failed to init {store_type}, reason: {error_msg}",
            StatusCode::MemoryConnectStoreExecutionError => "failed to connect {store_type}, reason: {error_msg}",
            StatusCode::MemoryStoreValidationInvalid => "{store_type} validation failed, reason: {error_msg}",
            StatusCode::MemoryMigrateMemoryExecutionError => "memory migration failed, reason: {error_msg}",
            StatusCode::MemoryRegisterOperationValidationInvalid => "failed to register operation for entity {entity_key} with schema_version {schema_version}, reason: {error_msg}",
            StatusCode::MemoryInitError => "memory initialization failed, reason: {error_msg}",
            StatusCode::MemoryGraphLanguageInvalid => "graph memory language invalid: {error_msg}",
            StatusCode::MemoryGraphEmbeddingCallFailed => {
                "graph memory embedding call failed, reason: {error_msg}"
            }
            StatusCode::MemoryGraphEmbedModelNotFound => {
                "graph memory embedder not configured: {error_msg}"
            }
            StatusCode::MemoryGraphInvokeLlmFailed => {
                "graph memory LLM invoke failed, reason: {error_msg}"
            }
            StatusCode::MemoryGraphPromptFilesMissing => {
                "graph memory prompt files not found in directory {prompt_dir}"
            }
            StatusCode::ToolchainAgentParamError => "toolchain agent parameter error, reason: {error_msg}",
            StatusCode::ToolchainOptimizerBackwardExecutionError => "toolchain optimizer_backword execution error, reason: {error_msg}",
            StatusCode::ToolchainOptimizerUpdateExecutionError => "toolchain optimizer_update execution error, reason: {error_msg}",
            StatusCode::ToolchainOptimizerParamError => "toolchain optimizer parameter error, reason: {error_msg}",
            StatusCode::ToolchainEvaluatorExecutionError => "toolchain evaluator execution error, reason: {error_msg}",
            StatusCode::ToolchainTrainerExecutionError => "toolchain trainer execution error, reason: {error_msg}",
            StatusCode::AgentRlRewardNameInvalid => "agent_rl reward name is invalid, reason: {error_msg}",
            StatusCode::AgentRlRewardNotFound => "agent_rl reward function not found, name='{name}'",
            StatusCode::ToolchainMetaTemplateExecutionError => "toolchain meta_template execution error, reason: {error_msg}",
            StatusCode::ToolchainFeedbackTemplateExecutionError => "toolchain feedback_template execution error, reason: {error_msg}",
            StatusCode::ToolchainBadCaseTemplateExecutionError => "toolchain bad_case_template execution error, reason: {error_msg}",
            StatusCode::PromptAssemblerVariableInitFailed => "prompt assembler_variable initialization failed, reason: {error_msg}",
            StatusCode::PromptAssemblerTemplateParamError => "prompt assembler_template parameter error, reason: {error_msg}",
            StatusCode::PromptTemplateRuntimeError => "prompt template runtime error, reason: {error_msg}",
            StatusCode::PromptTemplateNotFound => "prompt template not found, reason: {error_msg}",
            StatusCode::PromptTemplateInvalid => "prompt template is invalid, reason: {error_msg}",
            StatusCode::ModelProviderInvalid => "model provider is invalid, reason: {error_msg}",
            StatusCode::ModelCallFailed => "model call failed, reason: {error_msg}",
            StatusCode::ModelServiceConfigError => "model service config error, reason: {error_msg}",
            StatusCode::ModelConfigError => "model config error, reason: {error_msg}",
            StatusCode::ModelInvokeParamError => "model invoke parameter error, reason: {error_msg}",
            StatusCode::ModelClientConfigInvalid => "model client_config is invalid, reason: {error_msg}",
            StatusCode::ToolCardInvalid => "card is invalid, card={card}, error='{reason}'",
            StatusCode::ToolStreamNotSupported => "stream is not support, card={card}",
            StatusCode::ToolInvokeNotSupported => "invoke is not support, card={card}",
            StatusCode::ToolExecutionTimeout => "tool execution timed out, tool card={card}, timeout={timeout_ms}ms",
            StatusCode::ToolExecutionError => "tool execution error, tool card={card}, reason={reason}",
            StatusCode::ToolRestfulApiCardConfigInvalid => "config failed, {reason}",
            StatusCode::ToolRestfulApiExecutionTimeout => "execute {method} failed, request is timeout, timeout={timeout}s, card=[{card}]",
            StatusCode::ToolRestfulApiResponseSizeExceedLimit => "execute {method} failed, response is too big, max_size={max_length}b, actual={actual_length}b, card=[{card}]",
            StatusCode::ToolRestfulApiResponseError => "execute {method} failed, response error, code={code}, error='{reason}'",
            StatusCode::ToolRestfulApiExecutionError => "RestfulApi execute {method} failed, error='{reason}', card=[{card}]",
            StatusCode::ToolRestfulApiResponseProcessError => "RestfulApi parse response failed, error='{reason}', card=[{card}]",
            StatusCode::ToolLocalFunctionFuncNotSupported => "func is not supported, card={card}",
            StatusCode::ToolLocalFunctionExecutionError => "execute {method} failed, error='{reason}', card={card}",
            StatusCode::ToolMcpClientNotSupported => "mcp client is not supported, card={card}",
            StatusCode::ToolMcpExecutionError => "execute {method} failed, error='{reason}', card={card}",
            StatusCode::ToolOpenapiClientExecutionError => "openapi client execute error, error='{reason}'",
            StatusCode::CommonLogPathInvalid => "common log_path is invalid, reason: {error_msg}",
            StatusCode::CommonLogPathInitFailed => "common log_path initialization failed, reason: {error_msg}",
            StatusCode::CommonLogConfigProcessError => "common log_config process error, reason: {error_msg}",
            StatusCode::CommonLogConfigInvalid => "common log_config is invalid, reason: {error_msg}",
            StatusCode::CommonLogExecutionRuntimeError => "common log_execution runtime error, reason: {error_msg}",
            StatusCode::StoreVectorSchemaInvalid => "store vector_schema is invalid, reason: {error_msg}",
            StatusCode::StoreVectorDocInvalid => "store vector_doc is invalid, reason: {error_msg}",
            StatusCode::StoreVectorCollectionNotFound => "store vector_collection not found, collection_name={collection_name}",
            StatusCode::ConfigError => "configuration error",
            StatusCode::ParamError => "parameter error",
            StatusCode::CommonSslContextInitFailed => "common ssl_context initialization failed, reason: {error_msg}",
            StatusCode::CommonUserConfigProcessError => "common user_config process error, reason: {error_msg}",
            StatusCode::CommonJsonInputProcessError => "common json_input process error, reason: {error_msg}",
            StatusCode::CommonJsonExecutionProcessError => "common json_execution process error, reason: {error_msg}",
            StatusCode::CommonUrlInputInvalid => "common url_input is invalid, reason: {error_msg}",
            StatusCode::CommonSslCertInvalid => "common ssl_cert is invalid, reason: {error_msg}",
            StatusCode::CommonEncryptionError => "encryption failed, reason: {error_msg}",
            StatusCode::CommonDecryptionError => "decryption failed, reason: {error_msg}",
            StatusCode::SchemaValidateInvalid => "validate data with schema failed, error='{reason}', data={data}",
            StatusCode::SchemaFormatInvalid => "format data with schema failed, error='{reason}', data={data}",
            StatusCode::GuardrailBlocked => "guardrail blocked: risk_type='{risk_type}', risk_level='{risk_level}', event='{event}'",
            StatusCode::SysOperationError => "sys operation error",
            StatusCode::SysOperationManagerProcessError => "sys operation manager process error, process: {process}, reason: {error_msg}",
            StatusCode::SysOperationCardParamError => "sys operation card param error, reason: {error_msg}",
            StatusCode::SysOperationFsExecutionError => "file system operation execution error, execution: {execution}, reason: {error_msg}",
            StatusCode::SysOperationShellExecutionError => "shell operation execution error, execution: {execution}, reason: {error_msg}",
            StatusCode::SysOperationCodeExecutionError => "code operation execution error, execution: {execution}, reason: {error_msg}",
            StatusCode::SysOperationRegistryError => "sys operation registry error, process: {process}, reason: {error_msg}",
        }
    }

    /// Is this a validation-type error (input/constraint wrong, retry pointless)?
    /// Lists the original 33 variants explicitly so existing classification is stable.
    pub fn is_validation(&self) -> bool {
        matches!(
            self,
            StatusCode::ToolCardInvalid
                | StatusCode::ModelProviderInvalid
                | StatusCode::ConfigError
                | StatusCode::ParamError
                | StatusCode::AgentControllerTaskParamError
                | StatusCode::ResourceProviderInvalid
                | StatusCode::ContextEngineError
                | StatusCode::ResourceMcpServerParamInvalid
                | StatusCode::ToolStreamNotSupported
                | StatusCode::ToolMcpClientNotSupported
        )
    }

    /// Is this an execution-type error (runtime failure, potentially recoverable)?
    /// Lists the original 33 variants explicitly so existing classification is stable.
    pub fn is_execution(&self) -> bool {
        matches!(
            self,
            StatusCode::AgentControllerRuntimeError
                | StatusCode::AgentControllerTaskExecutionError
                | StatusCode::AgentControllerEventQueueError
                | StatusCode::AgentControllerEventHandlerError
                | StatusCode::ModelCallFailed
                | StatusCode::ToolExecutionError
                | StatusCode::ToolExecutionTimeout
                | StatusCode::SysOperationError
                | StatusCode::RunnerRunAgentError
                | StatusCode::RemoteAgentExecutionError
                | StatusCode::ResourceMcpServerConnectionError
                | StatusCode::ResourceMcpServerAddError
                | StatusCode::ResourceMcpServerRefreshError
                | StatusCode::ResourceMcpServerRemoveError
                | StatusCode::ResourceMcpToolGetError
                | StatusCode::ToolMcpExecutionError
        )
    }

    /// Semantic domain inferred from the code range (mirrors Java StatusMapping ranges).
    /// Informational hint only; the 7 rust-only variants reuse code values that may
    /// overlap a different java domain (e.g. RunnerError=130000 -> `multi_agent`).
    pub fn domain(&self) -> &'static str {
        match self.code() {
            0 => "success",
            -1 => "generic",
            100000..=100999 => "workflow",
            101000..=102999 => "component",
            110000..=110999 => "runner",
            111000..=111999 => "session",
            112000..=112999 => "graph",
            120000..=120999 | 123000..=123999 => "agent",
            130000..=132999 => "multi_agent",
            140000..=149999 => "context",
            150000..=154999 => "context_engine",
            155000..=157999 => "retrieval",
            158000..=159999 => "memory",
            170000..=179999 => "toolchain",
            180000..=189999 => "foundation",
            190000..=190999 => "security",
            199000..=199999 => "sys_operation",
            _ => "unknown",
        }
    }
}

impl fmt::Display for StatusCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}({})", self.name(), self.code())
    }
}

// ======================== ExceptionClass ========================

/// Control-flow semantics of an exception (mirrors the Java exception hierarchy,
/// collapsed to 5 classes). StatusCode identifies *which* failure; this encodes
/// *how to react* (retry / abort / terminate).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExceptionClass {
    /// Fatal, not recoverable (infrastructure broken).
    Framework,
    /// Not fatal, not recoverable (input wrong, retry pointless).
    Validation,
    /// Not fatal, recoverable (runtime, can retry).
    Execution,
    /// Non-error control-flow signal (cooperative stop).
    Termination,
    /// Runner-level stop carrying a reason.
    RunnerTermination,
}

// ======================== BaseError ========================

/// Framework unified exception base.
///
/// StatusCode is the primary semantic identifier; the variant encodes
/// control-flow semantics:
/// - Framework: fatal, not recoverable (infrastructure broken)
/// - Validation: not fatal, not recoverable (input wrong)
/// - Execution: not fatal, recoverable (runtime, can retry)
/// - Termination: non-error control-flow signal (cooperative stop)
/// - RunnerTermination: runner-level stop with a reason
///
/// `params` / `details` / `template_message` mirror Java BaseError
/// (params/templateMessage/details). External callers construct errors
/// exclusively through the `build_error*` / `*_error` helpers, so adding
/// fields here is non-breaking.
#[derive(Debug, thiserror::Error)]
pub enum BaseError {
    #[error("Framework error [{status}]: {message}")]
    Framework {
        status: StatusCode,
        message: String,
        source: Option<Box<dyn std::error::Error + Send + Sync>>,
        params: HashMap<String, Value>,
        details: Option<Value>,
        template_message: String,
    },

    #[error("Validation error [{status}]: {message}")]
    Validation {
        status: StatusCode,
        message: String,
        source: Option<Box<dyn std::error::Error + Send + Sync>>,
        params: HashMap<String, Value>,
        details: Option<Value>,
        template_message: String,
    },

    #[error("Execution error [{status}]: {message}")]
    Execution {
        status: StatusCode,
        message: String,
        source: Option<Box<dyn std::error::Error + Send + Sync>>,
        params: HashMap<String, Value>,
        details: Option<Value>,
        template_message: String,
    },

    #[error("Termination [{status}]: {message}")]
    Termination {
        status: StatusCode,
        message: String,
        params: HashMap<String, Value>,
    },

    #[error("Runner termination [{status}]: {reason}")]
    RunnerTermination {
        status: StatusCode,
        reason: String,
        params: HashMap<String, Value>,
    },
}

impl BaseError {
    pub fn status(&self) -> StatusCode {
        match self {
            BaseError::Framework { status, .. }
            | BaseError::Validation { status, .. }
            | BaseError::Execution { status, .. }
            | BaseError::Termination { status, .. }
            | BaseError::RunnerTermination { status, .. } => *status,
        }
    }

    pub fn code(&self) -> i32 {
        self.status().code()
    }

    pub fn message(&self) -> &str {
        match self {
            BaseError::Framework { message, .. }
            | BaseError::Validation { message, .. }
            | BaseError::Execution { message, .. }
            | BaseError::Termination { message, .. } => message,
            BaseError::RunnerTermination { reason, .. } => reason,
        }
    }

    pub fn params(&self) -> &HashMap<String, Value> {
        match self {
            BaseError::Framework { params, .. }
            | BaseError::Validation { params, .. }
            | BaseError::Execution { params, .. }
            | BaseError::Termination { params, .. }
            | BaseError::RunnerTermination { params, .. } => params,
        }
    }

    pub fn details(&self) -> Option<&Value> {
        match self {
            BaseError::Framework { details, .. }
            | BaseError::Validation { details, .. }
            | BaseError::Execution { details, .. } => details.as_ref(),
            BaseError::Termination { .. } | BaseError::RunnerTermination { .. } => None,
        }
    }

    pub fn template_message(&self) -> &str {
        match self {
            BaseError::Framework {
                template_message, ..
            }
            | BaseError::Validation {
                template_message, ..
            }
            | BaseError::Execution {
                template_message, ..
            } => template_message,
            BaseError::Termination { .. } | BaseError::RunnerTermination { .. } => "",
        }
    }

    pub fn is_fatal(&self) -> bool {
        matches!(self, BaseError::Framework { .. })
    }

    pub fn is_recoverable(&self) -> bool {
        matches!(self, BaseError::Execution { .. })
    }

    /// True for non-error control-flow terminations.
    pub fn is_termination(&self) -> bool {
        matches!(
            self,
            BaseError::Termination { .. } | BaseError::RunnerTermination { .. }
        )
    }

    /// Compact 3-field dict (back-compatible with the original to_dict).
    pub fn to_dict(&self) -> Value {
        serde_json::json!({
            "code": self.code(),
            "status": self.status().name(),
            "message": self.message(),
        })
    }

    /// Full map mirroring Java BaseError.toMap
    /// (code/status/message/params/raw_message/details).
    pub fn to_map(&self) -> Value {
        let raw = self.template_message();
        let mut map = serde_json::json!({
            "code": self.code(),
            "status": self.status().name(),
            "message": self.message(),
            "params": self.params(),
        });
        if !raw.is_empty() {
            map["raw_message"] = Value::String(raw.to_string());
        }
        if let Some(d) = self.details() {
            map["details"] = d.clone();
        }
        map
    }

    pub fn to_json(&self) -> String {
        self.to_map().to_string()
    }
}

// ======================== Template rendering ========================

/// Render a `{key}` template against a param map. Missing keys fall back to
/// `<missing:key>` (mirrors Java BaseError.formatTemplate).
pub fn format_template(template: &str, params: &HashMap<String, Value>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '{' {
            let mut key = String::new();
            let mut found = false;
            for nc in chars.by_ref() {
                if nc == '}' {
                    found = true;
                    break;
                }
                key.push(nc);
            }
            if found {
                match params.get(key.trim()) {
                    Some(Value::String(s)) => out.push_str(s),
                    Some(v) => out.push_str(&v.to_string()),
                    None => {
                        out.push_str("<missing:");
                        out.push_str(&key);
                        out.push('>');
                    }
                }
            } else {
                // unmatched '{' -> emit literally
                out.push('{');
                out.push_str(&key);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Render the StatusCode's errmsg template with params.
pub fn render_message(status: StatusCode, params: &HashMap<String, Value>) -> String {
    format_template(status.errmsg(), params)
}

// ======================== ErrorHelper ========================

/// Build an error from StatusCode, auto-selecting the class via StatusMapping.
pub fn build_error(status: StatusCode, message: impl Into<String>) -> BaseError {
    let template = status.errmsg().to_string();
    classify_and_build(status, message.into(), None, HashMap::new(), None, template)
}

/// Build an error with an underlying cause.
pub fn build_error_with_cause(
    status: StatusCode,
    message: impl Into<String>,
    cause: impl std::error::Error + Send + Sync + 'static,
) -> BaseError {
    let template = status.errmsg().to_string();
    let source = Some(Box::new(cause) as Box<dyn std::error::Error + Send + Sync>);
    classify_and_build(
        status,
        message.into(),
        source,
        HashMap::new(),
        None,
        template,
    )
}

/// Build an error carrying structured params. If `message` is empty, the
/// StatusCode's errmsg template is rendered against `params`.
pub fn build_error_with_params(
    status: StatusCode,
    message: impl Into<String>,
    params: HashMap<String, Value>,
) -> BaseError {
    let template = status.errmsg().to_string();
    let msg = {
        let m = message.into();
        if m.is_empty() {
            render_message(status, &params)
        } else {
            m
        }
    };
    classify_and_build(status, msg, None, params, None, template)
}

/// Build an error from key/value pairs (convenience over HashMap).
pub fn build_error_with_kv(
    status: StatusCode,
    message: impl Into<String>,
    kv: &[(&str, Value)],
) -> BaseError {
    let params: HashMap<String, Value> =
        kv.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    build_error_with_params(status, message, params)
}

/// Build an error with params + details (full Java BaseError shape).
pub fn build_error_full(
    status: StatusCode,
    message: impl Into<String>,
    params: HashMap<String, Value>,
    details: Option<Value>,
) -> BaseError {
    let template = status.errmsg().to_string();
    let msg = {
        let m = message.into();
        if m.is_empty() {
            render_message(status, &params)
        } else {
            m
        }
    };
    classify_and_build(status, msg, None, params, details, template)
}

/// Raise a framework-level (fatal) error.
pub fn system_error(status: StatusCode, message: impl Into<String>) -> BaseError {
    BaseError::Framework {
        status,
        message: message.into(),
        source: None,
        params: HashMap::new(),
        details: None,
        template_message: status.errmsg().to_string(),
    }
}

/// Raise a validation error (input wrong, not recoverable).
pub fn validate_error(status: StatusCode, message: impl Into<String>) -> BaseError {
    BaseError::Validation {
        status,
        message: message.into(),
        source: None,
        params: HashMap::new(),
        details: None,
        template_message: status.errmsg().to_string(),
    }
}

/// Raise an execution error (runtime, recoverable).
pub fn execution_error(status: StatusCode, message: impl Into<String>) -> BaseError {
    BaseError::Execution {
        status,
        message: message.into(),
        source: None,
        params: HashMap::new(),
        details: None,
        template_message: status.errmsg().to_string(),
    }
}

/// Alias of build_error (Java ErrorHelper.raiseError).
pub fn raise_error(status: StatusCode, message: impl Into<String>) -> BaseError {
    build_error(status, message)
}

/// Cooperative termination (non-error control flow).
pub fn terminate(status: StatusCode, message: impl Into<String>) -> BaseError {
    BaseError::Termination {
        status,
        message: message.into(),
        params: HashMap::new(),
    }
}

/// Runner-level termination carrying a reason.
pub fn runner_terminate(reason: impl Into<String>, status: StatusCode) -> BaseError {
    BaseError::RunnerTermination {
        status,
        reason: reason.into(),
        params: HashMap::new(),
    }
}

fn classify_and_build(
    status: StatusCode,
    message: String,
    source: Option<Box<dyn std::error::Error + Send + Sync>>,
    params: HashMap<String, Value>,
    details: Option<Value>,
    template_message: String,
) -> BaseError {
    match resolve_exception_class(status) {
        ExceptionClass::Validation => BaseError::Validation {
            status,
            message,
            source,
            params,
            details,
            template_message,
        },
        ExceptionClass::Execution => BaseError::Execution {
            status,
            message,
            source,
            params,
            details,
            template_message,
        },
        ExceptionClass::Termination => BaseError::Termination {
            status,
            message,
            params,
        },
        ExceptionClass::RunnerTermination => BaseError::RunnerTermination {
            status,
            reason: message,
            params,
        },
        ExceptionClass::Framework => BaseError::Framework {
            status,
            message,
            source,
            params,
            details,
            template_message,
        },
    }
}

// ======================== StatusMapping ========================

/// Resolve the exception class for a StatusCode (mirrors Java StatusMapping:
/// manual overrides + keyword rules + range bounds, collapsed to 5 classes).
pub fn resolve_exception_class(status: StatusCode) -> ExceptionClass {
    // Manual overrides — the 33 original variants keep their existing
    // is_validation/is_execution semantics so build_error stays back-compatible.
    if status.is_validation() {
        return ExceptionClass::Validation;
    }
    if status.is_execution() {
        return ExceptionClass::Execution;
    }

    // Rust-only variants (no Java counterpart) preserve their original
    // Framework classification so existing callers are unaffected.
    //
    // `AgentGroupAgentNotFound` joins them for a name-driven reason (D8 rename):
    // Python's `AGENT_TEAM_AGENT_NOT_FOUND` matches no keyword rule (Python's
    // `NOT_FOUND` is *not* a keyword; that is why `TOOL_NOT_FOUND_ERROR` needs a
    // manual override) and falls through to the 130000-range => RunnerError.
    // Rust's keyword list *does* treat `NOT_FOUND` as validation, so the renamed
    // `AGENT_GROUP_AGENT_NOT_FOUND` would otherwise silently become Validation.
    // Pin it to the RunnerError bucket (Framework) to keep the Python semantics.
    if matches!(
        status,
        StatusCode::RunnerError
            | StatusCode::SessionError
            | StatusCode::SessionNotFoundError
            | StatusCode::AgentGroupAgentNotFound
    ) {
        return ExceptionClass::Framework;
    }

    let name = status.name();
    let code = status.code();

    // Termination signals.
    if name.contains("TERMINATION") {
        return ExceptionClass::Termination;
    }

    // Keyword rules (Java-aligned). Order matters: validation keywords first.
    if name.contains("PARAM_INVALID")
        || name.contains("PARAM_ERROR")
        || name.contains("INPUT_INVALID")
        || name.contains("CONFIG_INVALID")
        || name.contains("CONFIG_ERROR")
        || name.contains("SCHEMA_VALIDATE")
        || name.contains("SCHEMA_FORMAT")
        || name.contains("NOT_FOUND")
        || name.contains("NOT_SUPPORT")
        || name.contains("INVALID")
    {
        return ExceptionClass::Validation;
    }
    if name.contains("EXECUTION_ERROR")
        || name.contains("CALL_FAILED")
        || name.contains("INVOKE_CALL_FAILED")
        || name.contains("INVOKE_FAILED")
        || name.contains("RUNTIME_ERROR")
        || name.contains("TIMEOUT")
        || name.contains("INIT_FAILED")
        || name.contains("INIT_ERROR")
        || name.contains("PROCESS_ERROR")
    {
        return ExceptionClass::Execution;
    }

    // Range bounds (Java-aligned coarse ranges).
    match code {
        100010..=100017
        | 110400..=110404
        | 110510
        | 111110
        | 112020..=112022
        | 112100..=112103
        | 180000..=180004
        | 181003..=181005
        | 182000
        | 182010
        | 182011
        | 182100
        | 182200
        | 182300
        | 183000..=183004
        | 186000..=186002
        | 188000..=188007
        | 189001..=189002
        | 199002 => ExceptionClass::Validation,
        _ => ExceptionClass::Framework,
    }
}

/// Build a fully-classified error from StatusCode (uses StatusMapping).
pub fn resolve_exception(status: StatusCode, message: impl Into<String>) -> BaseError {
    let template = status.errmsg().to_string();
    classify_and_build(status, message.into(), None, HashMap::new(), None, template)
}

// ======================== codegen templates ========================

/// Template bound to a StatusCode's errmsg, rendered with params.
/// (Mirrors Java ErrorMessageTemplate.)
#[derive(Debug, Clone)]
pub struct ErrorMessageTemplate {
    pub status: StatusCode,
    pub params: HashMap<String, Value>,
}

impl ErrorMessageTemplate {
    pub fn new(status: StatusCode) -> Self {
        Self {
            status,
            params: HashMap::new(),
        }
    }
    pub fn with(mut self, key: impl Into<String>, value: Value) -> Self {
        self.params.insert(key.into(), value);
        self
    }
    pub fn render(&self) -> String {
        render_message(self.status, &self.params)
    }
}

/// Template carrying a StatusCode + params, producing a BaseError.
/// (Mirrors Java StatusCodeTemplate.)
#[derive(Debug, Clone)]
pub struct StatusCodeTemplate {
    pub status: StatusCode,
    pub params: HashMap<String, Value>,
}

impl StatusCodeTemplate {
    pub fn new(status: StatusCode) -> Self {
        Self {
            status,
            params: HashMap::new(),
        }
    }
    pub fn with(mut self, key: impl Into<String>, value: Value) -> Self {
        self.params.insert(key.into(), value);
        self
    }
    pub fn build(self, message: impl Into<String>) -> BaseError {
        build_error_with_params(self.status, message, self.params)
    }
}

/// Spec describing a StatusCode (code + name + errmsg) for tooling/codegen.
/// (Mirrors Java StatusCodeSpec.)
#[derive(Debug, Clone)]
pub struct StatusCodeSpec {
    pub code: i32,
    pub name: &'static str,
    pub errmsg: &'static str,
}

impl StatusCodeSpec {
    pub fn from(status: StatusCode) -> Self {
        Self {
            code: status.code(),
            name: status.name(),
            errmsg: status.errmsg(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_code_values() {
        assert_eq!(StatusCode::Success.code(), 0);
        assert_eq!(StatusCode::Error.code(), -1);
        assert_eq!(StatusCode::ModelServiceConfigError.code(), 181000);
        assert_eq!(StatusCode::ToolExecutionError.code(), 182100);
        assert_eq!(StatusCode::ToolExecutionTimeout.code(), 182012);
    }

    #[test]
    fn status_code_name() {
        assert_eq!(StatusCode::Success.name(), "SUCCESS");
        assert_eq!(
            StatusCode::ModelProviderInvalid.name(),
            "MODEL_PROVIDER_INVALID"
        );
        assert_eq!(
            StatusCode::ToolExecutionTimeout.name(),
            "TOOL_EXECUTION_TIMEOUT"
        );
    }

    #[test]
    fn status_code_errmsg() {
        // every variant has a non-empty errmsg
        assert!(!StatusCode::Success.errmsg().is_empty());
        assert!(!StatusCode::ModelCallFailed.errmsg().is_empty());
        assert!(!StatusCode::ToolExecutionError.errmsg().is_empty());
        assert!(!StatusCode::ToolExecutionTimeout.errmsg().is_empty());
        // rust-only variants carry the short descriptions we assigned
        assert_eq!(StatusCode::RunnerError.errmsg(), "runner error");
        assert_eq!(StatusCode::ConfigError.errmsg(), "configuration error");
        assert_eq!(
            StatusCode::ContextEngineError.errmsg(),
            "context engine error"
        );
    }

    /// M01 — the four `AgentGroup*` codes added for the multi_agent batch (D8).
    ///
    /// Names/wording are the **Java-family** ones (`AGENT_GROUP_*` /
    /// `agent group …`), not Python's `AGENT_TEAM_*` / `agent team …`; the
    /// Python→Rust translation table lives in the multiagent plan §9.3.
    #[test]
    fn status_code_agent_group_family() {
        let family = [
            (
                StatusCode::AgentGroupAgentNotFound,
                132003,
                "AGENT_GROUP_AGENT_NOT_FOUND",
            ),
            (
                StatusCode::AgentGroupConfigInvalid,
                132004,
                "AGENT_GROUP_CONFIG_INVALID",
            ),
            (
                StatusCode::AgentGroupBusyInvalid,
                132005,
                "AGENT_GROUP_BUSY_INVALID",
            ),
            (
                StatusCode::AgentGroupStateInvalid,
                132006,
                "AGENT_GROUP_STATE_INVALID",
            ),
        ];
        let python_names = [
            "AGENT_TEAM_AGENT_NOT_FOUND",
            "AGENT_TEAM_CONFIG_INVALID",
            "AGENT_TEAM_BUSY_INVALID",
            "AGENT_TEAM_STATE_INVALID",
        ];
        for (i, (status, code, name)) in family.iter().enumerate() {
            assert_eq!(status.code(), *code);
            assert_eq!(status.name(), *name);
            assert!(!status.errmsg().is_empty());
            // D8: the name is deliberately NOT the Python name.
            assert_ne!(status.name(), python_names[i]);
            assert_eq!(status.domain(), "multi_agent");
        }

        // Message templates: Java-family wording, `{reason}` / `{error_msg}`
        // / `{team_name}` / `{session_id}` placeholders preserved.
        assert_eq!(
            StatusCode::AgentGroupAgentNotFound.errmsg(),
            "agent group agent not found error, reason: {error_msg}"
        );
        assert_eq!(
            StatusCode::AgentGroupConfigInvalid.errmsg(),
            "agent group config invalid, reason: {reason}"
        );
        assert_eq!(
            StatusCode::AgentGroupStateInvalid.errmsg(),
            "agent group state inconsistent, reason: {reason}"
        );

        // Classification (mirrors Python StatusMapping):
        //   * the three `*_INVALID` names hit the INVALID/CONFIG keyword => Validation
        //   * 132003 does *not* — Python's `NOT_FOUND` is not a keyword, so it
        //     falls through to the 130000 range => RunnerError (=> Framework).
        assert_eq!(
            resolve_exception_class(StatusCode::AgentGroupConfigInvalid),
            ExceptionClass::Validation
        );
        assert_eq!(
            resolve_exception_class(StatusCode::AgentGroupBusyInvalid),
            ExceptionClass::Validation
        );
        assert_eq!(
            resolve_exception_class(StatusCode::AgentGroupStateInvalid),
            ExceptionClass::Validation
        );
        assert_eq!(
            resolve_exception_class(StatusCode::AgentGroupAgentNotFound),
            ExceptionClass::Framework
        );
    }

    /// M01 — placeholder rendering of the new templates (incl. the two-arg busy one).
    #[test]
    fn agent_group_messages_render_params() {
        let busy = build_error_with_kv(
            StatusCode::AgentGroupBusyInvalid,
            "",
            &[
                ("team_name", serde_json::json!("t1")),
                ("session_id", serde_json::json!("s1")),
                ("reason", serde_json::json!("already running")),
            ],
        );
        assert_eq!(
            busy.message(),
            "agent group is busy, team='t1', session='s1', reason: already running"
        );

        let cfg = build_error_with_kv(
            StatusCode::AgentGroupConfigInvalid,
            "",
            &[("reason", serde_json::json!("max_agents must be > 0"))],
        );
        assert_eq!(
            cfg.message(),
            "agent group config invalid, reason: max_agents must be > 0"
        );

        let missing = build_error_with_kv(
            StatusCode::AgentGroupAgentNotFound,
            "",
            &[("error_msg", serde_json::json!("agent 'a' not registered"))],
        );
        assert_eq!(
            missing.message(),
            "agent group agent not found error, reason: agent 'a' not registered"
        );
    }

    #[test]
    fn status_code_display() {
        assert_eq!(format!("{}", StatusCode::Success), "SUCCESS(0)");
        assert_eq!(
            format!("{}", StatusCode::ModelCallFailed),
            "MODEL_CALL_FAILED(181002)"
        );
    }

    #[test]
    fn status_code_classification() {
        assert!(StatusCode::ModelProviderInvalid.is_validation());
        assert!(StatusCode::ToolCardInvalid.is_validation());
        assert!(!StatusCode::Success.is_validation());
        assert!(StatusCode::ModelCallFailed.is_execution());
        assert!(StatusCode::AgentControllerRuntimeError.is_execution());
        assert!(!StatusCode::Success.is_execution());
    }

    #[test]
    fn status_code_domain() {
        assert_eq!(StatusCode::Success.domain(), "success");
        assert_eq!(StatusCode::AgentToolNotFound.domain(), "agent");
        assert_eq!(StatusCode::ModelCallFailed.domain(), "foundation");
        assert_eq!(StatusCode::SysOperationError.domain(), "sys_operation");
    }

    #[test]
    fn build_error_auto_classifies() {
        let validation = build_error(StatusCode::ParamError, "bad param");
        assert!(matches!(validation, BaseError::Validation { .. }));

        let execution = build_error(StatusCode::ModelCallFailed, "call failed");
        assert!(matches!(execution, BaseError::Execution { .. }));

        let framework = build_error(StatusCode::Error, "generic error");
        assert!(matches!(framework, BaseError::Framework { .. }));
    }

    #[test]
    fn base_error_accessors() {
        let e = build_error(StatusCode::SessionNotFoundError, "not found");
        assert_eq!(e.code(), 190001);
        assert_eq!(e.message(), "not found");
        // SessionNotFoundError is neither validation nor execution -> Framework (fatal)
        assert!(e.is_fatal());
        assert!(!e.is_recoverable());
    }

    #[test]
    fn base_error_to_dict() {
        let e = build_error(StatusCode::ConfigError, "config broke");
        let dict = e.to_dict();
        assert_eq!(dict["code"], 188000);
        assert_eq!(dict["status"], "CONFIG_ERROR");
    }

    #[test]
    fn format_template_renders_and_missing() {
        let mut params = HashMap::new();
        params.insert("name".to_string(), Value::String("world".to_string()));
        let rendered = format_template("hello {name}, {missing}", &params);
        assert_eq!(rendered, "hello world, <missing:missing>");
    }

    #[test]
    fn render_message_uses_errmsg_template() {
        let params = HashMap::new();
        let rendered = render_message(StatusCode::ModelCallFailed, &params);
        assert!(!rendered.is_empty());
    }

    #[test]
    fn build_error_with_params_carries_params() {
        let mut params = HashMap::new();
        params.insert("k".to_string(), Value::String("v".to_string()));
        let e = build_error_with_params(StatusCode::ParamError, "bad", params);
        assert_eq!(e.message(), "bad");
        assert_eq!(e.params().get("k").unwrap(), "v");
    }

    #[test]
    fn termination_variants() {
        let t = terminate(StatusCode::Error, "done");
        assert!(t.is_termination());
        assert!(!t.is_fatal());
        let r = runner_terminate("user cancel", StatusCode::Error);
        assert!(r.is_termination());
        assert_eq!(r.message(), "user cancel");
    }

    #[test]
    fn status_mapping_resolves_new_variants() {
        // java-only variant: keyword INPUT_INVALID -> Validation
        assert_eq!(
            resolve_exception_class(StatusCode::WorkflowExecuteInputInvalid),
            ExceptionClass::Validation
        );
        // java-only variant: EXECUTION_ERROR -> Execution
        assert_eq!(
            resolve_exception_class(StatusCode::WorkflowExecutionError),
            ExceptionClass::Execution
        );
        // default -> Framework
        assert_eq!(
            resolve_exception_class(StatusCode::Success),
            ExceptionClass::Framework
        );
    }

    #[test]
    fn to_map_has_six_fields() {
        let mut params = HashMap::new();
        params.insert("k".to_string(), Value::String("v".to_string()));
        let e = build_error_full(
            StatusCode::ParamError,
            "bad",
            params,
            Some(Value::String("detail".to_string())),
        );
        let map = e.to_map();
        assert_eq!(map["code"], 188001);
        assert_eq!(map["status"], "PARAM_ERROR");
        assert_eq!(map["message"], "bad");
        assert_eq!(map["params"]["k"], "v");
        assert_eq!(map["details"], "detail");
        assert!(map.get("raw_message").is_some());
    }

    #[test]
    fn codegen_templates() {
        let t = StatusCodeTemplate::new(StatusCode::ModelCallFailed)
            .with("error_msg", Value::String("timeout".to_string()))
            .build("call failed");
        assert!(matches!(t, BaseError::Execution { .. }));
        let rendered = ErrorMessageTemplate::new(StatusCode::ModelCallFailed)
            .with("error_msg", Value::String("x".to_string()))
            .render();
        assert!(rendered.contains("x") || rendered.contains("missing"));
        let spec = StatusCodeSpec::from(StatusCode::Success);
        assert_eq!(spec.code, 0);
        assert_eq!(spec.name, "SUCCESS");
    }
}
