/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2025-2025. All rights reserved.
 */
#ifndef JIUWEN_LITE_INCLUDE_WORKFLOW_H
#define JIUWEN_LITE_INCLUDE_WORKFLOW_H

#include "Component.h"

#if defined(__GNUC__) || defined(__clang__)
#define SET_VISIBLE __attribute__((visibility("default")))
#else
#define SET_VISIBLE
#endif

namespace jiuwen {

class WorkflowImpl;

class SET_VISIBLE Workflow {
public:
    /* *
     * @brief 构造函数，根据配置初始化图
     * @param config 图的配置
     */
    explicit Workflow(const WorkflowConfig& config);

    /* *
     * @brief 构造函数，根据IRJson初始化图
     * @param IRJson 图的IRJson表示
     */
    explicit Workflow(const std::string& IRJson);

    /* *
     * @brief 虚析构函数
     */
    virtual ~Workflow() = default;

    /* *
     * @brief 添加节点
     * @param config 要添加的节点的配置
     * @return 是否添加成功
     */
    bool AddComponent(const ComponentConfig& config);

    /* *
     * @brief 添加边
     * @param srcComponentId 源节点ID
     * @param destCompId 目标节点ID
     * @return 是否添加成功
     */
    bool AddConnect(const std::string& srcCompId, const std::string& destCompId);

    /* *
     * @brief 添加条件边
     * @param switchId switchCase ID
     * @param branchId 分支ID
     * @param destCompId 目标节点ID
     * @return 是否添加成功
     */
    bool AddConditionConnect(const std::string& switchCompId, const std::string& branchId,
                             const std::string& destCompId);

    /* *
     * @brief 添加子图
     * @param workflowId:子图的ID
     * @return 是否添加成功
     */
    bool AddSubWorkflow(const std::string& workflowId);

    /* *
     * 获取GraphImpl的指针。
     *
     * @return 返回一个std::unique_ptr，指向GraphImpl实例。
     */
    std::shared_ptr<WorkflowImpl> GetWorkflowImpl();

    /* *
     * 获取Workflow的配置信息
     *
     * @return 返回WorkflowConfig
     */
    const WorkflowConfig& GetWorkflowConfig() const;

private:
    WorkflowConfig workflowConfig_;
    std::shared_ptr<WorkflowImpl> workflowImpl_;
};

using WorkflowPtr = Workflow*;
}  // namespace jiuwen
#endif  // JIUWEN_LITE_INCLUDE_WORKFLOW_H