/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2025-2025. All rights reserved.
 */

#ifndef JIUWEN_LITE_AGENTS_TASKTRACEMANAGER_H
#define JIUWEN_LITE_AGENTS_TASKTRACEMANAGER_H
#include <unordered_map>
#include <vector>
#include <memory>
#include <mutex>
#include <string>
#include <functional>

#include "BaseTrace.h"

#ifndef SET_VISIBLE
#define SET_VISIBLE __attribute__((visibility("default")))
#endif

namespace common {

#ifndef JIUWEN_DISABLE_TRACE
// 【跨 so 导出修复】jiuwen_core 编译配置 CXX_VISIBILITY_PRESET hidden，
// tvservice SA 的 TraceJsonSerializer 需跨 so 调用本类（FetchCoreSpans），
// 未显式导出会链接期 undefined reference，导致 LLM core spans 永远拉不到
class SET_VISIBLE TaskTraceManager {
public:
    using FlushCallback = std::function<void(const std::string&)>;

    static TaskTraceManager& Instance();

    // ===== Trace 生命周期（新增核心接口） =====
    template <typename TraceT, typename... Args>
    std::shared_ptr<TraceT> BeginTrace(const std::string& taskId, const std::string& traceId,
                                       const std::string& parentTraceId, Args&&... args)
    {
        auto trace = std::make_shared<TraceT>(std::forward<Args>(args)...);

        trace->taskId = taskId;
        trace->traceId = traceId;
        trace->parentTraceId = parentTraceId;

        trace->OnStart();

        std::lock_guard<std::mutex> lock(mutex_);
        runningTraces_[taskId][traceId] = trace;
        return trace;
    }

    template <typename TraceT>
    TraceT* GetRunningTrace(const std::string& taskId, const std::string& traceId)
    {
        std::lock_guard<std::mutex> lock(mutex_);
        auto taskIt = runningTraces_.find(taskId);
        if (taskIt == runningTraces_.end()) {
            return nullptr;
        }

        auto traceIt = taskIt->second.find(traceId);
        if (traceIt == taskIt->second.end()) {
            return nullptr;
        }

        return static_cast<TraceT*>(traceIt->second.get());
    }

    void EndTrace(const std::string& taskId, const std::string& traceId);

    // ===== 已完成 Trace =====
    void Push(const std::shared_ptr<BaseTrace>& trace);

    // 存储没有taskid的trace
    void CacheTrace(const std::string& agentId, const std::shared_ptr<BaseTrace>& trace);

    // 把同一个agent下缓存的trace都取出，放入taskId对应的已完成trace队列中
    void FlushCachedTrace(const std::string& agentId, const std::string& taskId);

    std::vector<std::shared_ptr<BaseTrace>> GetTaskTraces(const std::string& taskId) const;

    void PrintTaskTree(const std::string& taskId) const;
    void ClearTask(const std::string& taskId);

    // 注册 sidecar flush 回调（插件化出口，设计文档 §3.3）
    // 各服务启动时注册自己的 flush 函数，core 的 FlushToSidecar 会遍历所有已注册回调逐个调用
    void RegisterSidecarFlusher(FlushCallback cb);

    // 获取已注册的回调列表（仅供测试/调试）
    std::vector<FlushCallback> GetRegisteredFlushers() const;

    // ===== 调试诊断：用于 LLM span 丢失场景的 reqId 对齐检查 =====
    // 返回 taskId 样本（最多 sampleLimit 个），同时通过 out 参数返回 task 总数 / trace 总数
    std::vector<std::string> ListTaskIds(size_t& outTaskCount, size_t& outTotalTraceCount,
                                         size_t sampleLimit = 10) const;

    // 【插件化】获取 taskId 的所有 span，转成通用 SpanView 结构
    // 宿主调用此接口导出 core span，无需 dynamic_cast 具体子类
    std::vector<common::SpanView> GetTaskTracesAsSpanViews(const std::string& taskId) const;

    // 【时间账本方】sidecar 外部 span 区间登记：
    // 宿主观测/工具（SCREEN/GUI）与 core 壳 span（LLM_ASSEMBLE 组装段）在组装窗口内
    // 各自计时导致重叠，由宿主在 span 闭合时把绝对区间登记给 core，
    // core 导出（GetTaskTracesAsSpanViews）时统一扣减输出独占段——账本方唯一化，
    // 消除导出端壳去重的近似猜测。startTs/endTs 为进程内 steady_clock 绝对时刻，
    // 与 core trace 同时钟域，无跨基准换算误差。
    void RecordExternalSpan(const std::string& taskId, const std::string& stepId,
                            const std::string& type,
                            const std::chrono::steady_clock::time_point& startTs,
                            const std::chrono::steady_clock::time_point& endTs);

    // 遍历所有已注册的 sidecar flush 回调，逐个调用（设计文档 §3.3 插件化出口）
    void FlushToSidecar(const std::string& taskId) const;

    struct TaskSummary {
        // 决策层纯 LLM（新增：扩展为三维统计 avg/max/sum，设计文档 §3.3）
        int64_t planTimeMs = 0;
        int64_t planMaxMs = 0;
        double planAvgMs = 0.0;
        int planCount = 0;

        int64_t observeTimeMs = 0;
        int64_t observeMaxMs = 0;
        double observeAvgMs = 0.0;
        int observeCount = 0;

        int64_t intentTimeMs = 0;
        int64_t rewriteTimeMs = 0;
        int64_t summaryTimeMs = 0;

        int64_t toolTimeMs = 0;
        int64_t toolMaxMs = 0;
        double toolAvgMs = 0.0;
        int toolCount = 0;

        int64_t embeddingTimeMs = 0;

        // Token 统计（新增：max）
        int64_t promptTokens = 0;
        int64_t completionTokens = 0;
        int64_t totalTokens = 0;
        int64_t promptTokensMax = 0;
        int64_t completionTokensMax = 0;
    };

    TaskSummary SummarizeTask(const std::string& taskId);

private:
    TaskTraceManager() = default;

    // 【时间账本方】sidecar 登记的外部 span 区间（绝对时刻，按 taskId 聚合）
    struct ExternalSpan {
        std::string stepId;
        std::string type;
        std::chrono::steady_clock::time_point start;
        std::chrono::steady_clock::time_point end;
    };

private:
    mutable std::mutex mutex_;

    // 已完成 trace
    std::unordered_map<std::string, std::vector<std::shared_ptr<BaseTrace>>> taskTraces_;

    // sidecar 外部区间（导出壳段扣减用）
    std::unordered_map<std::string, std::vector<ExternalSpan>> externalSpans_;

    // 正在运行的 trace（新增）
    std::unordered_map<std::string, std::unordered_map<std::string, std::shared_ptr<BaseTrace>>> runningTraces_;

    // 缓存的trace agentId -> cached traces (taskId empty)
    std::unordered_map<std::string, std::vector<std::shared_ptr<BaseTrace>>> cachedTracesByAgent_;

    // 【插件化】sidecar flush 回调列表（设计文档 §5.2：改为成员，复用 mutex_）
    std::vector<FlushCallback> sidecarFlushers_;
};

#else  // JIUWEN_DISABLE_TRACE —— 纯血版本（设计文档 §6.6 编译开关）
// 【编译隔离】接口签名与开启版完全一致（core 内部 37 处调用点零改动），
// 仅剔除"已完成 trace 的持久存储、统计、树打印、sidecar 落盘回调"：
// - BeginTrace 仍在运行表保活对象，EndTrace 结束计时后立即释放——
//   ScopedTrace::operator-> / GetRunningTrace 的对象生命周期与开启版逐点一致；
// - 历史数据零留存（RAM 只含在途 span）；
// - 全部 inline，不产生任何导出符号（对应 TaskTraceManager.cpp 不参与编译）。
class TaskTraceManager {
public:
    using FlushCallback = std::function<void(const std::string&)>;

    static TaskTraceManager& Instance()
    {
        static TaskTraceManager instance;
        return instance;
    }

    template <typename TraceT, typename... Args>
    std::shared_ptr<TraceT> BeginTrace(const std::string& taskId, const std::string& traceId,
                                       const std::string& parentTraceId, Args&&... args)
    {
        auto trace = std::make_shared<TraceT>(std::forward<Args>(args)...);

        trace->taskId = taskId;
        trace->traceId = traceId;
        trace->parentTraceId = parentTraceId;

        trace->OnStart();

        std::lock_guard<std::mutex> lock(mutex_);
        runningTraces_[taskId][traceId] = trace;
        return trace;
    }

    template <typename TraceT>
    TraceT* GetRunningTrace(const std::string& taskId, const std::string& traceId)
    {
        std::lock_guard<std::mutex> lock(mutex_);
        auto taskIt = runningTraces_.find(taskId);
        if (taskIt == runningTraces_.end()) {
            return nullptr;
        }

        auto traceIt = taskIt->second.find(traceId);
        if (traceIt == taskIt->second.end()) {
            return nullptr;
        }

        return static_cast<TraceT*>(traceIt->second.get());
    }

    void EndTrace(const std::string& taskId, const std::string& traceId)
    {
        std::shared_ptr<BaseTrace> trace;

        {
            std::lock_guard<std::mutex> lock(mutex_);
            auto taskIt = runningTraces_.find(taskId);
            if (taskIt == runningTraces_.end()) {
                return;
            }

            auto traceIt = taskIt->second.find(traceId);
            if (traceIt == taskIt->second.end()) {
                return;
            }
            trace = traceIt->second;
            taskIt->second.erase(traceIt);
        }

        trace->OnEnd();  // 结束计时即可，不落库
    }

    void Push(const std::shared_ptr<BaseTrace>&) {}
    void CacheTrace(const std::string&, const std::shared_ptr<BaseTrace>&) {}
    void FlushCachedTrace(const std::string&, const std::string&) {}
    std::vector<std::shared_ptr<BaseTrace>> GetTaskTraces(const std::string&) const { return {}; }
    void PrintTaskTree(const std::string&) const {}
    void ClearTask(const std::string&) {}
    void RegisterSidecarFlusher(FlushCallback) {}
    std::vector<FlushCallback> GetRegisteredFlushers() const { return {}; }
    std::vector<std::string> ListTaskIds(size_t&, size_t&, size_t = 10) const { return {}; }
    std::vector<common::SpanView> GetTaskTracesAsSpanViews(const std::string&) const { return {}; }
    // 【时间账本方】纯血版空实现：不存外部区间（签名与开启版一致，宿主调用点零改动）
    void RecordExternalSpan(const std::string&, const std::string&, const std::string&,
                            const std::chrono::steady_clock::time_point&,
                            const std::chrono::steady_clock::time_point&) {}
    void FlushToSidecar(const std::string&) const {}

    // 字段与开启版保持一致（仅作 SummarizeTask 返回值占位；纯血版恒返回空统计）
    struct TaskSummary {
        int64_t planTimeMs = 0;
        int64_t planMaxMs = 0;
        double planAvgMs = 0.0;
        int planCount = 0;

        int64_t observeTimeMs = 0;
        int64_t observeMaxMs = 0;
        double observeAvgMs = 0.0;
        int observeCount = 0;

        int64_t intentTimeMs = 0;
        int64_t rewriteTimeMs = 0;
        int64_t summaryTimeMs = 0;

        int64_t toolTimeMs = 0;
        int64_t toolMaxMs = 0;
        double toolAvgMs = 0.0;
        int toolCount = 0;

        int64_t embeddingTimeMs = 0;

        int64_t promptTokens = 0;
        int64_t completionTokens = 0;
        int64_t totalTokens = 0;
        int64_t promptTokensMax = 0;
        int64_t completionTokensMax = 0;
    };

    TaskSummary SummarizeTask(const std::string&) { return {}; }

private:
    TaskTraceManager() = default;
    mutable std::mutex mutex_;
    std::unordered_map<std::string, std::unordered_map<std::string, std::shared_ptr<BaseTrace>>> runningTraces_;
};
#endif  // JIUWEN_DISABLE_TRACE

}  // namespace common
#endif  // JIUWEN_LITE_AGENTS_TASKTRACEMANAGER_H
