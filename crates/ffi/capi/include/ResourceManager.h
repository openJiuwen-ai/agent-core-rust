/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2025-2026. All rights reserved.
 */
#ifndef JIUWEN_LITE_AGENTS_RESOURCEMANAGER_H
#define JIUWEN_LITE_AGENTS_RESOURCEMANAGER_H

#include <functional>
#include <string>
#include <vector>

#include "Agent.h"
#include "BaseDB.h"
#include "BaseModel.h"
#include "Component.h"
#include "ErrorCode.h"
#include "Tool.h"
#include "Workflow.h"

#if defined(__GNUC__) || defined(__clang__)
#define SET_VISIBLE __attribute__((visibility("default")))
#else
#define SET_VISIBLE
#endif

namespace jiuwen {

/** 工具调用数据结构 */
struct SET_VISIBLE ToolData {
    std::string toolName;  // 工具调用名称
    std::string status;  // 工具调用状态："starting","success","failed"
    std::string inputParams;  // 输入参数（JSON字符串格式）
    std::string outputResult;  // 输出结果（JSON字符串格式，仅在调用后钩子中有效）
    std::string errorMessage;  // 错误信息（仅在失败时有效）
};

struct SET_VISIBLE SkillResourceConfig {
    std::vector<std::string> skillDirs;  // 非空时优先使用多 skill 根路径
    std::vector<std::string> skillNames;  // 预留字段，当前版本暂不生效
};

struct SET_VISIBLE SkillListItem {
    std::string name;
    std::string description;
    bool enabled = true;
};

class SET_VISIBLE ResourceManager {
public:
    ResourceManager(const ResourceManager&) = delete;
    ResourceManager& operator=(const ResourceManager&) = delete;

    /**
     * @brief 获取ResourceManager单例对象
     * @return ResourceManager单例的引用
     */
    static ResourceManager& GetInstance();

    /**
     * @brief 注册工具
     * @param name 工具名称
     * @param creator 工具创建函数
     * @param toolInfo 工具元信息
     * @return 注册成功返回true，失败返回false
     */
    static ErrorCode RegisterTool(const ToolInfo& toolInfo, std::function<std::shared_ptr<Tool>()> creator);

    /**
     * @brief 注册MCP服务器
     * @param serverInfo MCP服务器信息
     * @return 注册成功返回true，失败返回false
     */
    static ErrorCode RegisterMCPServer(const std::string& serverInfo);

    /**
    * @brief 注册意图工具
    * @param intentInfo 意图信息
    * @return 注册成功返回true，失败返回false
    */
    static ErrorCode RegisterIntent(const std::string& intentInfo);

    /**
     * @brief 注册 Skill 资源配置
     * @param skillConfig Skill 资源配置
     * @return 注册成功返回true，失败返回false
     */
    static ErrorCode RegisterSkill(const SkillResourceConfig& skillConfig);

    /**
     * @brief 列出已加载 skill 及启用状态
     */
    static std::vector<SkillListItem> ListSkills();

    /**
     * @brief 设置 skill 是否出现在大模型可选工具列表中
     */
    static bool SetSkillEnabled(const std::string& name, bool enabled);

    /**
     * @brief 注册组件
     * @param type 组件类型
     * @param version 组件版本
     * @param creator 组件创建函数
     * @return 注册成功返回true，失败返回false
     */
    ErrorCode RegisterComponent(const std::string& type, const std::string& version,
                           std::function<std::unique_ptr<jiuwen::Component>(const jiuwen::ComponentConfig&)> creator);

    /**
     * @brief 注册工作流
     * @param name 工作流名称
     * @param creator 工作流创建函数
     * @param workflowInfo 工作流元信息
     * @return 注册成功返回true，失败返回false
     */
    ErrorCode RegisterWorkflow(const ToolInfo& workflowInfo,
                               std::function<std::shared_ptr<jiuwen::Workflow>()> creator);

    /**
     * @brief 注册智能体
     * @param name 智能体名称
     * @param creator 智能体创建函数
     * @param agentInfo 智能体卡片信息
     * @return 注册成功返回true，失败返回false
     */
    ErrorCode RegisterAgent(const AgentCard& agentInfo, std::function<std::shared_ptr<jiuwen::Agent>()> creator);

    /**
     * @brief 注册模型
     * @param name 模型名称
     * @param creator 模型创建函数
     * @return 注册成功返回true，失败返回false
     */
    ErrorCode RegisterModel(const std::string& name,
                            std::function<std::unique_ptr<jiuwen::BaseModel>(const jiuwen::ModelConfig&)> creator);

    /**
     * @brief 注册数据库
     * @param name 数据库名称
     * @param creator 数据库创建函数
     * @return 注册成功返回true，失败返回false
     */
    ErrorCode RegisterDB(const std::string& name,
                         std::function<std::shared_ptr<jiuwen::BaseDB>(const jiuwen::DBConfig&)> creator);

private:
    ResourceManager() = default;
    ~ResourceManager() = default;

    SkillResourceConfig skillConfig_;
};

// 用于 Tool 的注册辅助类
template <typename T>
class SET_VISIBLE ToolRegisterHelper {
public:
    ToolRegisterHelper()
    {
        ResourceManager::GetInstance().RegisterTool(T::setToolInfo(),
                                                    []()->std::shared_ptr<Tool> { return std::make_shared<T>(); });
    }
};

// 用于 Component 的注册辅助类
template <typename T>
class SET_VISIBLE ComponentRegisterHelper {
public:
    ComponentRegisterHelper(const std::string& type, const std::string& version)
    {
        ResourceManager::GetInstance().RegisterComponent(type, version,
            [](const ComponentConfig& config)->std::unique_ptr<Component> { return std::make_unique<T>(config); });
    }
};
}  // namespace jiuwen

// 用于 Tool 的注册宏
#define REGISTER_TOOL(className) static jiuwen::ToolRegisterHelper<className> reg_##className

// 用于 Component 的注册宏
#define REGISTER_COMPONENT(type, version, className) \
    static jiuwen::ComponentRegisterHelper<className> reg_##className(type, version)

#endif  // JIUWEN_LITE_AGENTS_RESOURCEMANAGER_H