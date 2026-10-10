/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

#ifndef JIUWEN_LITE_AGENTS_AGENTSTRUCT_H
#define JIUWEN_LITE_AGENTS_AGENTSTRUCT_H

#include <map>
#include <memory>
#include <string>
#include <functional>
#include <regex>
#include <variant>
#include <vector>
#include <optional>

#include "BaseDB.h"
#include "ErrorCode.h"

#if defined(__GNUC__) || defined(__clang__)
#define SET_VISIBLE __attribute__((visibility("default")))
#else
#define SET_VISIBLE
#endif

namespace jiuwen {
inline constexpr const char* AGENTIO_HEADER_MESSAGE_ID = "messageId";
inline constexpr uint64_t AGENTIO_DEFAULT_TIMEOUT_MS = 30000;  // 30秒
inline constexpr uint64_t AGENTIO_MIN_TIMEOUT_MS = 1000;  // 最小1秒
inline constexpr uint64_t AGENTIO_MAX_TIMEOUT_MS = 300000;  // 最大5分钟
inline constexpr int AGENTIO_SEND_TIMEOUT_MS = 200;  // 发送超时时间
inline constexpr int AGENTIO_MAX_RETRIES = 5;  // 最大重试次数
inline constexpr size_t AGENTIO_MAX_QUEUE_SIZE = 0;  // 队列最大大小(0表示无限制)
inline constexpr int AGENTIO_CLOSE_JOIN_TIMEOUT_MS = 5000;  // 关闭等待超时时间
inline constexpr int AGENTIO_QUEUE_CLEAR_WAIT_MS = 10;  // 队列清空等待间隔时间

enum class TaskStatus {
    PENDING,  // 已创建，尚未开始
    RUNNING,
    SUCCESS,
    FAILED,
    CANCELLED,  // 被取消
    PAUSED,  // 暂停
};

enum class SourceType { UNKNOWN = 0, IMAGE = 1, VIDEO = 2, AUDIO = 3 };

struct Base64Source {
    std::string mediaFormat;  // image/jpeg audio/mpeg 媒体格式支持模型侧解码
    std::string base64Data;  // base64字符串
};

/**
 * Base64Source和url二选一
 */
struct MultimodalFile {
    SourceType type{SourceType::UNKNOWN};
    std::variant<std::monostate, std::string, Base64Source> source;  // 空/模型服务可访问的网址/base64编码多模态文件支持
    std::unordered_map<std::string, AnyValue> attributes;  // 可以配置视频fps等扩展参数
};

enum class FormatType { DASHSCOPE, OPENAI, DEEPSEEK, GLM };

struct SET_VISIBLE ModelConfig {
    std::string apiKey;
    std::string apiBase;
    std::map<std::string, AnyValue> conf;
    FormatType formatType{FormatType::OPENAI};  // 发送给大模型的messages格式
};

struct ContextEngineConfig {
    std::map<DBType, DBConfig> dbConfigs;  // 数据库相关配置
    ModelConfig modelConfig;  // Context Engine内部使用模型
    ModelConfig embeddingConfig;  // Context Engine内部使用embedding模型
    size_t maxConversationNum = 100;  // 默认最大支持100个会话
    float semanticThreshold = 1.0f;  // 上下文语义检索阈值，默认1.0
};

// 工具相关配置
struct ToolDBConfig {
    jiuwen::DBConfig dbConfig;  // 数据库相关配置
    std::map<std::string, std::function<std::shared_ptr<jiuwen::BaseDB>(const jiuwen::DBConfig&)>>
        customDBCreators;  // 数据库创建函数，供DatabaseFactory创建实例
};

enum class AgentType { REACT, PLAN_EXECUTE, WORKFLOW };

// 工具层级选择配置项
struct ToolSelectorConfig {
    bool useToollery{false};  // 是否启用 toollery 联合检索
    std::vector<std::string> ToolCategories;  // 工具类别
    jiuwen::ToolDBConfig DBconfig;  // 数据库配置
    jiuwen::ModelConfig modelConfig;  // embedding模型配置
    int toolleryTopK{10};
    float toolleryScoreFloor{0.25f};
    int classNumber;  // 工具类别数量
    int classTopK;
    int toolTopK;
};

struct SET_VISIBLE SwitchConfig {
    bool reflection{true};  // 反思任务是否结束,避免小模型提前结束执行
    bool summary{true};  // 针对执行结果进行总结
    bool addPrompt{true};  // 增加提示词,避免小模型概率性无法完成较长任务
    bool modelRoute{false};  // 是否开启模型路由
};

enum class RouterType {
    MF = 0,
};

struct SET_VISIBLE ModelRouterConfig {
    RouterType strategy{RouterType::MF};
    ModelConfig embeddingConfig;  // embedding配置
    std::map<std::string, ModelConfig> modelPool;  // 候选模型池,modelId:modelConfig
};

enum class SET_VISIBLE DebugMode { DEBUG_OFF = 0, DEBUG_LOW_CODE_AGENT = 1, DEBUG_WORKFLOW = 2 };

struct SET_VISIBLE AgentConfig {
    std::string name;
    std::string id;
    std::string version;
    std::string description;
    std::unordered_map<std::string, std::string> promptTemplates;
    std::vector<std::string> skillDirs;  // 非空时覆盖默认 skill 根目录列表
    ModelConfig modelConfig;
    AgentType mode{AgentType::REACT};
    uint32_t maxTurn{10};  // 最大循环次数
    ContextEngineConfig contextEngineConfig;  // 由AgentConfig持有ContextEngineConfig
    bool useToolSelector{false};
    ToolSelectorConfig toolSelectorConfig;
    SwitchConfig switchConfig;
    ModelRouterConfig modelRouterConfig;  // 模型路由配置
};

struct SET_VISIBLE Response {
    ErrorCode errorCode;  // 错误码
    TaskStatus status;  // 任务执行状态
    std::string message;
};

struct SET_VISIBLE Request {
    std::string sessionId;
    std::string requestId;  // 请求ID
    std::string query;
    std::vector<std::shared_ptr<MultimodalFile>> multimodalFiles;  // 多模态文件
    std::unordered_map<std::string, AnyValue> inputs;
};

struct SET_VISIBLE WorkflowRequest : Request {
    std::string workflowId;  // workflow id
    std::string workflowVersion;  // 版本
    bool runOnCloud{false};  // 是否云侧执行
};

struct AgentSkill {
    std::string description;
    std::optional<std::vector<std::string>> examples;
    std::string id;
    std::optional<std::vector<std::string>> inputModes;
    std::string name;
    std::optional<std::vector<std::string>> outputModes;
    std::optional<std::vector<std::string>> security;
    std::vector<std::string> tags;
};

struct SET_VISIBLE AgentCard {
    std::string description;
    std::string name;
    std::vector<AgentSkill> skills;
};

struct AgentRegistrationInfo {
    AgentCard card;
    std::shared_ptr<jiuwen::AgentConfig> config;
};

enum class SET_VISIBLE DeleteMemoryMode : uint8_t {
    SINGLE = 0,  // 单个删除
    BATCH = 1,  // 批量删除
    CONDITIONAL = 2,  // 条件删除
    ALL = 3  // 删除全部记忆
};

enum class SET_VISIBLE MemoryType : uint8_t {
    SHORT_TERM = 0,  // 短期记忆
    LONG_TERM = 1,  // 长期记忆
};

enum class SET_VISIBLE UserInputType { TEXT = 0, CHOICE = 1, NUMERIC = 2, PHOTO = 3 };

enum class SET_VISIBLE UserResponseType { SUCCESS = 0, TIMEOUT = 1, CANCELLED = 2, ERROR = 3 };

struct SET_VISIBLE UserResponse {
    UserResponseType responseType{UserResponseType::ERROR};
    std::string userInput;
    std::string errorMessage;
};

enum class SET_VISIBLE StreamMode { OUTPUT = 0, TRACE = 1, CUSTOM = 2, COMPONENT = 3 };

enum class SET_VISIBLE StreamCode {
    PARTIAL_CONTENT = 0,
    MESSAGE_END = 1,
};

/** 用户输入请求信息  */
struct UserInputRequestInfo {
    std::string requestId;  // 请求唯一标识
    std::string feedback;  // 提示信息
    UserInputType inputType;  // 输入类型
    std::vector<std::string> options;  // 可选项（用于 CHOICE）
    uint64_t timeoutMs;  // 超时极速（毫秒）
};

/** 统一的流式输出数据载体 */
struct SET_VISIBLE StreamData {
    std::vector<StreamMode> modes;  // 数据所属的流模式集合
    int code{static_cast<int>(StreamCode::PARTIAL_CONTENT)};  // 状态码
    std::string payload;  // 数据载荷（JSON格式字符串）
    std::unordered_map<std::string, std::string> headers;  // 元信息（会话/工作流/节点）
};

/**
 * 流过滤器：用于订阅（消费者）侧的过滤
 * - mode：订阅的目标模式
 * - filterMap：对 headers 的等值过滤，key -> 允许的字符串取值列表
 */
struct SET_VISIBLE StreamFilter {
    StreamMode mode;
    std::unordered_map<std::string, std::vector<std::string>> filterMap;
};

}  // namespace jiuwen
#endif  // JIUWEN_LITE_AGENTS_AGENTSTRUCT_H
