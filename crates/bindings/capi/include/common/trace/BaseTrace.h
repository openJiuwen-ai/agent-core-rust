/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2025-2025. All rights reserved.
 */

#ifndef JIUWEN_LITE_AGENTS_BASETRACE_H
#define JIUWEN_LITE_AGENTS_BASETRACE_H

#include <string>
#include <chrono>
#include <cstdint>
#include <vector>
#include "TraceType.h"
#include "SpanView.h"

namespace common {
struct BaseTrace {
    TraceType type;

    std::string traceId;
    std::string taskId;
    std::string parentTraceId;

    std::chrono::steady_clock::time_point startTime;
    std::chrono::steady_clock::time_point endTime;

    // 新增：内容字段（设计文档 §5.1）
    std::string input;   // 输入内容摘要
    std::string output;  // 输出内容摘要
    // 扩展属性说明：core 子类用强类型字段（如 LLMTrace::model / promptTokens），
    // 由各自 ToSpanView() 搬运进 SpanView::attrs；业务层（sidecar）直接塞
    // SpanView::attrs——两种风格各得其所，不设 BaseTrace 级自由属性通道。

    virtual ~BaseTrace() = default;

    void OnStart();
    void OnEnd();
    int64_t DurationMs() const;

    virtual const char* TraceName() const = 0;
    virtual void Print(int indent = 0) const = 0;
    virtual bool IsLLMTrace() const { return false; }

    // 【插件化】纯虚方法：转成通用 SpanView 结构
    // 让宿主（tvservice/音箱/车载）无需 dynamic_cast 即可消费 core span
    // 设计文档参考：§4.4（SpanView 对外接口数据结构）
    virtual common::SpanView ToSpanView() const = 0;

    // 【段级导出】一个 trace 可导出多个平级段 span（如规划拆分为组装/推理/解析三段）。
    // 返回值约定：每个段 view 的 startMs/endMs 是"相对本 trace startTime 的毫秒偏移"，
    // 由 TaskTraceManager::GetTaskTracesAsSpanViews 统一叠加到全局时间轴；
    // 标识字段（stepId/parentStepId/taskId/name）由本层实现负责完整填充。
    // 边界只允许在本层填写，ToSpanView 中不允许填（防止两处互相覆盖）。
    // 默认实现 = 单段覆盖全程（现状行为），不覆写的子类零改动。
    virtual std::vector<common::SpanView> ToSpanViews() const
    {
        std::vector<common::SpanView> views;
        common::SpanView v = ToSpanView();
        v.stepId = traceId;
        v.parentStepId = parentTraceId;
        v.taskId = taskId;
        v.name = TraceName();
        v.startMs = 0;
        v.endMs = static_cast<uint64_t>(DurationMs());
        views.push_back(std::move(v));
        return views;
    }
};
}  // namespace common

#endif  // JIUWEN_LITE_AGENTS_BASETRACE_H
