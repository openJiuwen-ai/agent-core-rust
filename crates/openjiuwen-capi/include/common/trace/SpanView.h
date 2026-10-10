/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2025-2025. All rights reserved.
 */

#ifndef JIUWEN_CORE_SPANVIEW_H
#define JIUWEN_CORE_SPANVIEW_H

#include <string>
#include <map>
#include <cstdint>

namespace common {

/**
 * 通用 span 视图结构（插件化导出接口）
 *
 * 用途：core 的 BaseTrace 子类通过 ToSpanView() 转成这个对外导出的数据结构，
 * 让宿主（tvservice/音箱/车载）无需 dynamic_cast 具体类即可消费。
 *
 * 设计文档参考：§3.3（插件化）、§4.4（SpanView 对外接口数据结构）
 */
struct SpanView {
    std::string stepId;         // span 唯一 ID
    std::string parentStepId;   // 父 span ID（空表示根）
    std::string taskId;         // 请求 ID（reqId）
    std::string type;           // span 类型（PLAN/LLM_CALL/TOOL/OBS/GUI/...）
    std::string name;           // span 名称（human-readable，如 "tv_open"）

    uint64_t startMs = 0;       // 起始时间（相对 baseTime，毫秒）
    uint64_t endMs = 0;         // 结束时间（相对 baseTime，毫秒）

    std::string input;          // 输入内容（prompt/tool 参数/观测截图路径等）
    std::string output;         // 输出内容（LLM 响应/tool 结果/OCR 文本等）

    std::map<std::string, std::string> attrs;  // 扩展属性（model/decision/toolName/dumpMs 等）

    // 辅助方法：计算 duration
    uint64_t DurationMs() const {
        return (endMs > startMs) ? (endMs - startMs) : 0;
    }
};

} // namespace common

#endif // JIUWEN_CORE_SPANVIEW_H
