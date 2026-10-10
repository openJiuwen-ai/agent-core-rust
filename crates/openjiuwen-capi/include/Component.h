/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2025-2025. All rights reserved.
 */
#ifndef JIUWEN_LITE_INCLUDE_COMPONENT_H
#define JIUWEN_LITE_INCLUDE_COMPONENT_H

#include <regex>
#include <unordered_set>
#include "AgentStruct.h"

#if defined(__GNUC__) || defined(__clang__)
#define SET_VISIBLE __attribute__((visibility("default")))
#else
#define SET_VISIBLE
#endif

namespace jiuwen {
// 异常处理相关常量
inline constexpr double COMPONENT_TIMEOUT_DEFAULT = 60.0;  // 组件执行超时时间，单位秒
inline constexpr int RETRY_TIMES_DEFAULT = 0;  // 组件执行重试次数

// workflow配置信息
struct SET_VISIBLE WorkflowConfig {
    std::string id;
    std::string name;
    std::string version;
    std::string description;
};

// 异常处理类型
enum class SET_VISIBLE ExceptionHandleType {
    INTERRUPT = 0,  // 中断工作流，默认值
    RETURN_DEFAULT = 1,  // 返回设定内容
    EXCEPTION_BRANCH = 2  // 执行异常分支
};

// 定义基本类型
struct SET_VISIBLE ComponentParameterConfig {
    std::string id;
    std::string type;
    std::string description;
    std::string sourceType;
    bool required{false};
    AnyValue schema;
};

struct SET_VISIBLE ComponentParameterConfigGroup {
    std::vector<ComponentParameterConfig> inputs;
    std::vector<ComponentParameterConfig> outputs;
};

// 组件异常处理配置
struct SET_VISIBLE ExceptionHandleConfig {
    double timeout{COMPONENT_TIMEOUT_DEFAULT};
    int retryTime{RETRY_TIMES_DEFAULT};
    ExceptionHandleType type{ExceptionHandleType::INTERRUPT};
    std::unordered_map<std::string, AnyValue> defaultOutputs;
};

// 组件输入输出类型的配置
struct SET_VISIBLE ComponentParameterConfigs {
    ComponentParameterConfigGroup userFields;
    ComponentParameterConfigGroup systemFields;
    ComponentParameterConfigGroup preDefinedFields;
    ExceptionHandleConfig exceptionConfig;
    std::unordered_map<std::string, AnyValue> fields;
};

struct SET_VISIBLE ComponentConfig {
    std::string id;
    std::string name;
    std::string type;
    std::string typeVersion;
    std::string executeSide;  // 可选值：cloud/device/default,端侧默认值为device
    std::unordered_map<std::string, AnyValue> inputs;
    std::unordered_map<std::string, AnyValue> outputs;
    ComponentParameterConfigs configs;
    std::unordered_map<std::string, std::string> branches;

    bool IsExceptHandleTypeSupported(ExceptionHandleType handleType) const
    {
        return configs.exceptionConfig.type == handleType;
    }
    std::string ToString() const
    {
        return "componentId: " + id + ", name: " + name + ", type: " + type + ", executeSide: " + executeSide;
    }
};

using ComponentIOInfos = std::unordered_map<std::string, AnyValue>;
// 节点运行过程中的上下文信息
struct SET_VISIBLE RuntimeContext {
    DebugMode debugMode{DebugMode::DEBUG_OFF};  // 调试模式
    WorkflowConfig workflowConfig;
    std::string agentId;
    std::string agentName;
    std::string agentVersion;
    std::string sessionId;
    // 运行时上下文信息,如：cloudEdgeCollab
    std::unordered_map<std::string, AnyValue> context;
};

// 定义节点执行结果的结构
struct SET_VISIBLE ComponentResult {
    int code{0};  // COMPONENT_SUCCESS: 0; COMPONENT_ERROR: -1;
    std::string message{};
    ComponentIOInfos componentOutput{};  // 节点输出数据
};

class SET_VISIBLE Component {
public:
    /* *
     * @brief 构造函数，初始化节点配置
     * @param componentConfig 节点配置信息
     */
    explicit Component(const ComponentConfig& componentConfig) : compConfig_(componentConfig)
    {
    }

    /* *
     * @brief 虚析构函数
     */
    virtual ~Component() = default;

    /* *
     * @brief 运行节点，处理输入信息
     * @param input 节点输入信息
     * @param context 运行时上下文信息
     * @return 节点运行结果
     */
    virtual ComponentResult Run(const ComponentIOInfos& input, const std::shared_ptr<RuntimeContext>& context);

    /* *
     * @brief 外部触发超时信号
     * @param 外部设定超时时间
     */
    virtual void NotifyTimeout(int times);

    /* *
     * @brief 外部触发取消信号
     * @return 取消是否成功
     */
    virtual void NotifyCancel();

    /* *
     * @brief 流回调函数，处理流式输入
     * @param data 共享指针，指向流数据对象
     * @param context 运行时上下文信息
     * @return 返回处理结果
     */
    virtual void ProcessStreamInput(const std::shared_ptr<StreamData>& data,
                                    const std::shared_ptr<RuntimeContext>& context);

    /**
     * 获取流过滤器。
     * @param filter 流过滤器的引用，用于存储获取到的过滤器信息。
     * @return 如果成功获取流过滤器，返回true；否则，返回false。
     */
    virtual bool GetStreamFilter(StreamFilter& filter);

    /* *
     * @brief 获取节点配置信息
     * @return 节点配置信息
     */
    const ComponentConfig& GetConfig() const;

    /* *
     * @brief Interaction等待用户输入
     * @param context 运行时上下文信息
     * @param feedback 反馈信息
     * @param inputType 用户输入类型，默认为文本输入
     * @param timeoutMs 超时时间，默认为AGENTIO_DEFAULT_TIMEOUT_MS
     * @param options 可选的输入选项
     * @return 用户响应
     */
    UserResponse WaitForUserInput(const std::shared_ptr<RuntimeContext>& context, const std::string& feedback,
                                  UserInputType inputType = UserInputType::TEXT,
                                  uint64_t timeoutMs = AGENTIO_DEFAULT_TIMEOUT_MS,
                                  const std::vector<std::string>& options = {});

    /**
     * @brief 远程执行消息接口
     * 通过该接口可以向远程服务发送执行请求，并接收执行结果。该方法支持流式回调，可用于执行需要长时间运行的远程任务或服务调用。
     *
     * @param input 组件的输入参数
     * @param messageName 消息名称，标识要执行的具体远程服务:AgentPluginExecute/AgentLLMExecute/AgentCodeExecute
     * @param context 运行时上下文信息，包含端云协同需要的数据
     * @param callback 回调函数，用于流式接收执行结果
     * @return ComponentResult
     */
    ComponentResult RemoteExecute(const std::unordered_map<std::string, AnyValue>& input,
                                  const std::string& messageName, const std::shared_ptr<RuntimeContext>& context,
                                  const std::function<void(const std::shared_ptr<StreamData>&)>& callback);

    /* *
     * @brief 将数据输出到流式队列
     * @param data 待输出的数据
     * @param context 运行时上下文信息
     * @return 如果数据成功写入，返回true；否则，返回false。
     */
    bool StreamOutput(const std::shared_ptr<StreamData>& data, const std::shared_ptr<RuntimeContext>& context) const;

    /* *
     * @brief 记录额外的调试信息
     * @param debugInfo 待记录的调试信息字符串
     * @return 记录成功返回true，否则返回false
     */
    bool RecordAdditionalInfo(const std::shared_ptr<RuntimeContext>& context, const std::string& debugInfo) const;

protected:
    ComponentConfig compConfig_;
};

using ComponentPtr = Component*;
}  // namespace jiuwen
#endif  // JIUWEN_LITE_INCLUDE_COMPONENT_H