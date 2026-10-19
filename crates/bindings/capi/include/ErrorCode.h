/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

#ifndef JIUWEN_LITE_AGENTS_ERRORCODE_H
#define JIUWEN_LITE_AGENTS_ERRORCODE_H

namespace jiuwen {
enum class ErrorCode : int {
    // ================= 成功 =================
    SUCCESS = 0,

    // ================= 通用 (11) =================
    INVALID_PARAM = 11001,
    REQUEST_ID_IS_EMPTY = 11002,  // requestId is empty
    LLM_RESPONSE_ERROR = 11003,  // 大模型返回错误
    API_KEY_OR_API_BASE_EMPTY = 11004,  // APIKey or APIBase empty
    INVALID_LENGTH = 11005,  // 长度不符合要求
    INVALID_REGEX = 11006,  // 参数正则校验不符合要求

    // ================= 资源管理相关 (12) =================

    // ================= Agent (13) =================
    REQUEST_IS_NULL = 13001,  // 请求为空
    AGENT_ID_IS_EMPTY = 13002,  // AgentId为空
    VALIDATE_MULTIMODAL_FILE_FAIL = 13003,  // 多模态文件校验失败
    SUBSCRIBE_STREAM_QUEUE_FAILED = 13004,  // 订阅消息队列失败
    SESSION_ID_IS_EMPTY = 13005,  // SessionId为空
    EXECUTE_TASK_FAILED = 13101,  // 执行任务失败
    STOP_TASK_FAILED = 13102,  // 停止任务失败
    PAUSE_TASK_FAILED = 13103,  // 暂停任务失败
    RESUME_TASK_FAILED = 13104,  // 恢复任务失败
    CREATE_TASK_FAIL = 13105,  // 创建任务失败
    TASK_FAILED = 13106,  // 任务失败
    TASK_IS_RUNNING = 13107,  // 同一requestId的任务正在执行中
    TASK_OCCUR_EXCEPTION = 13108,  // 任务异常
    SESSION_IS_RUNNING = 13109,  // 当前session已有任务运行,不允许同时运行两个任务
    SESSION_IS_CLOSING = 13110,  // 当前session正在关闭所有任务,不再接受新任务
    TASK_NOT_SUPPORT_STOP = 13111,  // 任务不支持停止
    TASK_NOT_SUPPORT_PAUSE = 13112,  // 任务不支持暂停
    TASK_NOT_SUPPORT_RESUME = 13113,  // 任务不支持恢复
    NO_PAUSED_TASK = 13114,  // 没有暂停的任务
    NO_RUNNING_TASK = 13115,  // 没有正在运行的任务
    NO_RUNNING_OR_PAUSED_TASK = 13116,  // 没有正在运行或暂停的任务
    DELETE_CONVERSATION_FAILED = 13201,  // 删除会话失败
    TOOL_NAME_IS_EMPTY = 13303,  // tool name is empty
    WORKFLOW_NAME_IS_EMPTY = 13304,  // workflow name is empty
    AGENT_NAME_IS_EMPTY = 13305,  // agent name is empty
    GET_AGENT_INFO_FAILED = 13306,  // 获取Agent信息失败
    DUPLICATE_TOOL_CALL = 13307,  // 重复以相同参数调用相同的工具，仍无法完成任务
    REACH_MAX_ITERATION = 13308,  // React达到最大迭代轮数
    EXCEED_SKILL_MAX_DEPTH_LIMIT = 13310,  // 超过skill调用最大深度

    // ================= 工作流 (14) =================
    GET_WORKFLOW_INFO_FAILED = 14001,  // 获取工作流信息失败

    // ================= 工具 (15) =================
    GET_TOOL_INFO_FAILED = 15001,  // 获取工具信息失败
    INTENT_CONFIG_ERROR = 15002,  // intent配置错误
    SERVER_CONFIG_ERROR = 15003,  // mcp server配置错误
    TOOL_RESULT_FORMAT_ERROR = 15004, // 工具结果格式错误
    TOOL_INVOKE_CRASH = 15005, // 工具调用crash

    // ================= 上下文 (16) =================
    DELETE_MEMORY_FAILED = 16001,  // 删除记忆失败

    // ================= Interaction (17) =================
    REQUEST_NOT_FOUND = 17001,  // 参数校验失败，请求未找到
    SUBMIT_FAIL = 17003,  // 提交失败,查看日志
};
}
#endif  // JIUWEN_LITE_AGENTS_ERRORCODE_H
