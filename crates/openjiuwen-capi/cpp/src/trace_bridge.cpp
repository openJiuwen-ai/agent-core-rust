/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * Trace 桥：BaseTrace 计时 + TaskTraceManager 本地账本（按原实现重建），
// 并把 4 个跨 ABI 出口接到 capi：
 * - RegisterSidecarFlusher → 首次注册时挂 capi flush trampoline
 *   （Rust 引擎落 span 时唤醒本地 flusher）；
 * - RecordExternalSpan → 本地登记 + 转发 capi（steady → epoch 换算）；
 * - ListTaskIds / GetTaskTracesAsSpanViews → 本地 + capi span 合并导出。
 * LLM token 统计：LLMTrace 不跨 ABI，token 用量由 Rust 内核以 llm_usage
 * chunk 透传，agent_bridge.cpp 记入下方 shim 账本，SummarizeTask 读取快照。
 */
#include "shim_detail.h"

#include <algorithm>
#include <chrono>
#include <cstdio>

namespace jiuwen {
namespace shim {

// ============================================================
// LLM token 用量账本（键 = task_id = requestId）
// 每次 LLM 调用一个 llm_usage chunk：累加为任务总量，单次值取 max，
// 对齐旧 LLMTrace 的统计口径。
// ============================================================

namespace {

struct LlmUsageEntry {
    int64_t promptTokens = 0;
    int64_t completionTokens = 0;
    int64_t promptTokensMax = 0;
    int64_t completionTokensMax = 0;
};

std::mutex& LlmUsageMutex()
{
    static std::mutex mutex;
    return mutex;
}

std::unordered_map<std::string, LlmUsageEntry>& LlmUsageLedger()
{
    static std::unordered_map<std::string, LlmUsageEntry> ledger;
    return ledger;
}

} // namespace

void RecordLlmUsage(const std::string& taskId, int64_t promptTokens, int64_t completionTokens)
{
    if (taskId.empty() || (promptTokens <= 0 && completionTokens <= 0)) {
        return;
    }
    std::lock_guard<std::mutex> lock(LlmUsageMutex());
    LlmUsageEntry& entry = LlmUsageLedger()[taskId];
    entry.promptTokens += promptTokens;
    entry.completionTokens += completionTokens;
    entry.promptTokensMax = std::max(entry.promptTokensMax, promptTokens);
    entry.completionTokensMax = std::max(entry.completionTokensMax, completionTokens);
}

LlmUsageStats TakeLlmUsage(const std::string& taskId)
{
    std::lock_guard<std::mutex> lock(LlmUsageMutex());
    const auto it = LlmUsageLedger().find(taskId);
    if (it == LlmUsageLedger().end()) {
        return LlmUsageStats{};
    }
    LlmUsageStats stats;
    stats.promptTokens = it->second.promptTokens;
    stats.completionTokens = it->second.completionTokens;
    stats.promptTokensMax = it->second.promptTokensMax;
    stats.completionTokensMax = it->second.completionTokensMax;
    return stats;
}

void ClearLlmUsage(const std::string& taskId)
{
    std::lock_guard<std::mutex> lock(LlmUsageMutex());
    LlmUsageLedger().erase(taskId);
}

} // namespace shim
} // namespace jiuwen

namespace common {

using SteadyTime = std::chrono::steady_clock::time_point;

// ============================================================
// BaseTrace 计时（原样重建）
// BaseTrace.h 未标 SET_VISIBLE，而 tvservice 的 BeginTrace 内联模板会跨 so
// 调用 OnStart/OnEnd（旧库同样导出这三个符号），因此定义处显式导出。
// ============================================================

#define SHIM_TRACE_EXPORT JIUWEN_SHIM_EXPORT

void BaseTrace::OnStart()
{
    startTime = std::chrono::steady_clock::now();
}

void BaseTrace::OnEnd()
{
    endTime = std::chrono::steady_clock::now();
}

int64_t BaseTrace::DurationMs() const
{
    return std::chrono::duration_cast<std::chrono::milliseconds>(endTime - startTime).count();
}

// ============================================================
// TaskTraceManager
// ============================================================

namespace {

// steady_clock 时刻 → Unix epoch 毫秒（进程内换算，误差为一次取钟）。
int64_t SteadyToEpochMs(const SteadyTime& tp)
{
    const auto nowSteady = std::chrono::steady_clock::now();
    const auto nowEpochMs =
        std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::system_clock::now().time_since_epoch())
            .count();
    const auto deltaMs = std::chrono::duration_cast<std::chrono::milliseconds>(tp - nowSteady).count();
    return nowEpochMs + deltaMs;
}

// capi flush trampoline：Rust 侧落 span → 唤醒本地 flusher（只注册一次）。
void TraceFlushTrampoline(void* userdata, openjiuwen_string_view task_id, openjiuwen_json_view spans)
{
    (void)userdata;
    (void)spans;
    TaskTraceManager::Instance().FlushToSidecar(jiuwen::shim::ToString(task_id));
}

void EnsureCapiFlusherRegistered()
{
    static bool registered = []() {
        openjiuwen_trace_callbacks callbacks{};
        callbacks.struct_size = sizeof(callbacks);
        callbacks.userdata = nullptr;
        callbacks.flush = &TraceFlushTrampoline;
        callbacks.destroy = nullptr;
        jiuwen::shim::ErrorSlot err;
        return openjiuwen_trace_register_sidecar_flusher(&callbacks, err.ptr()) == OPENJIUWEN_STATUS_OK;
    }();
    (void)registered;
}

} // namespace

TaskTraceManager& TaskTraceManager::Instance()
{
    static TaskTraceManager instance;
    return instance;
}

void TaskTraceManager::EndTrace(const std::string& taskId, const std::string& traceId)
{
    std::shared_ptr<BaseTrace> trace;
    {
        std::lock_guard<std::mutex> lock(mutex_);
        const auto taskIt = runningTraces_.find(taskId);
        if (taskIt == runningTraces_.end()) {
            return;
        }
        const auto traceIt = taskIt->second.find(traceId);
        if (traceIt == taskIt->second.end()) {
            return;
        }
        trace = traceIt->second;
        taskIt->second.erase(traceIt);
    }
    trace->OnEnd();
    {
        std::lock_guard<std::mutex> lock(mutex_);
        taskTraces_[taskId].push_back(trace);
    }
}

void TaskTraceManager::Push(const std::shared_ptr<BaseTrace>& trace)
{
    if (trace == nullptr) {
        return;
    }
    std::lock_guard<std::mutex> lock(mutex_);
    taskTraces_[trace->taskId].push_back(trace);
}

void TaskTraceManager::CacheTrace(const std::string& agentId, const std::shared_ptr<BaseTrace>& trace)
{
    if (trace == nullptr) {
        return;
    }
    std::lock_guard<std::mutex> lock(mutex_);
    cachedTracesByAgent_[agentId].push_back(trace);
}

void TaskTraceManager::FlushCachedTrace(const std::string& agentId, const std::string& taskId)
{
    std::lock_guard<std::mutex> lock(mutex_);
    const auto it = cachedTracesByAgent_.find(agentId);
    if (it == cachedTracesByAgent_.end() || it->second.empty()) {
        return;
    }
    auto& traces = taskTraces_[taskId];
    traces.insert(traces.end(), it->second.begin(), it->second.end());
    cachedTracesByAgent_.erase(it);
}

std::vector<std::shared_ptr<BaseTrace>> TaskTraceManager::GetTaskTraces(const std::string& taskId) const
{
    std::lock_guard<std::mutex> lock(mutex_);
    const auto it = taskTraces_.find(taskId);
    return it == taskTraces_.end() ? std::vector<std::shared_ptr<BaseTrace>>{} : it->second;
}

void TaskTraceManager::PrintTaskTree(const std::string& taskId) const
{
    const auto traces = GetTaskTraces(taskId);
    std::fprintf(stderr, "[TaskTraceManager] task %s: %zu traces\n", taskId.c_str(), traces.size());
    for (const auto& trace : traces) {
        if (trace != nullptr) {
            trace->Print(0);
        }
    }
}

void TaskTraceManager::ClearTask(const std::string& taskId)
{
    {
        std::lock_guard<std::mutex> lock(mutex_);
        taskTraces_.erase(taskId);
        externalSpans_.erase(taskId);
    }
    jiuwen::shim::ClearLlmUsage(taskId);
    jiuwen::shim::ErrorSlot err;
    (void)openjiuwen_trace_clear_task(jiuwen::shim::Sv(taskId), err.ptr());
}

void TaskTraceManager::RegisterSidecarFlusher(FlushCallback cb)
{
    if (!cb) {
        return;
    }
    {
        std::lock_guard<std::mutex> lock(mutex_);
        sidecarFlushers_.push_back(std::move(cb));
    }
    EnsureCapiFlusherRegistered();
}

std::vector<TaskTraceManager::FlushCallback> TaskTraceManager::GetRegisteredFlushers() const
{
    std::lock_guard<std::mutex> lock(mutex_);
    return sidecarFlushers_;
}

std::vector<std::string> TaskTraceManager::ListTaskIds(size_t& outTaskCount, size_t& outTotalTraceCount,
                                                       size_t sampleLimit) const
{
    std::vector<std::string> samples;
    {
        std::lock_guard<std::mutex> lock(mutex_);
        outTaskCount = taskTraces_.size();
        outTotalTraceCount = 0;
        for (const auto& entry : taskTraces_) {
            outTotalTraceCount += entry.second.size();
            if (samples.size() < sampleLimit) {
                samples.push_back(entry.first);
            }
        }
    }
    // 合并 capi 侧（Rust 引擎登记的外部 span 任务），去重。
    jiuwen::shim::OwnedJsonRef out;
    jiuwen::shim::ErrorSlot err;
    if (openjiuwen_trace_list_task_ids(0, sampleLimit, out.ptr(), err.ptr()) == OPENJIUWEN_STATUS_OK) {
        const nlohmann::json parsed = out.Parse();
        if (parsed.is_object() && parsed.contains("task_ids") && parsed["task_ids"].is_array()) {
            for (const auto& taskId : parsed["task_ids"]) {
                if (taskId.is_string()) {
                    const std::string id = taskId.get<std::string>();
                    if (std::find(samples.begin(), samples.end(), id) == samples.end() &&
                        samples.size() < sampleLimit) {
                        samples.push_back(id);
                    }
                }
            }
        }
    }
    return samples;
}

std::vector<common::SpanView> TaskTraceManager::GetTaskTracesAsSpanViews(const std::string& taskId) const
{
    const std::vector<std::shared_ptr<BaseTrace>> traces = GetTaskTraces(taskId);
    std::vector<common::SpanView> views;
    jiuwen::shim::OwnedJsonRef out;
    jiuwen::shim::ErrorSlot err;
    nlohmann::json capiSpans = nlohmann::json::array();
    if (openjiuwen_trace_get_task_spans(jiuwen::shim::Sv(taskId), out.ptr(), err.ptr()) ==
        OPENJIUWEN_STATUS_OK) {
        capiSpans = out.Parse();
    }

    SteadyTime baseTime{};
    bool haveLocalBase = false;
    if (!traces.empty()) {
        baseTime = traces.front()->startTime;
        for (const auto& trace : traces) {
            if (trace->startTime < baseTime) {
                baseTime = trace->startTime;
            }
        }
        haveLocalBase = true;
    }
    int64_t baseEpochMs = haveLocalBase ? SteadyToEpochMs(baseTime) : 0;
    if (!haveLocalBase && capiSpans.is_array()) {
        for (const auto& span : capiSpans) {
            if (span.is_object()) {
                const int64_t start = span.value("start_time", static_cast<int64_t>(0));
                if (start != 0 && (baseEpochMs == 0 || start < baseEpochMs)) {
                    baseEpochMs = start;
                }
            }
        }
    }
    if (haveLocalBase) {
        const auto relativeMs = [&baseTime](const SteadyTime& ts) -> uint64_t {
            return ts >= baseTime
                ? static_cast<uint64_t>(
                      std::chrono::duration_cast<std::chrono::milliseconds>(ts - baseTime).count())
                : 0;
        };
        for (const auto& trace : traces) {
            for (common::SpanView view : trace->ToSpanViews()) {
                const SteadyTime segStart = trace->startTime + std::chrono::milliseconds(view.startMs);
                const SteadyTime segEnd = trace->startTime + std::chrono::milliseconds(view.endMs);
                view.startMs = relativeMs(segStart);
                view.endMs = relativeMs(segEnd);
                views.push_back(std::move(view));
            }
        }
    }
    if (capiSpans.is_array()) {
        for (const auto& span : capiSpans) {
            if (!span.is_object()) {
                continue;
            }
            common::SpanView view;
            view.stepId = span.value("trace_id", std::string());
            view.parentStepId = span.value("invoke_id", std::string());
            view.taskId = taskId;
            view.type = span.value("invoke_type", std::string());
            view.name = span.value("name", std::string());
            const int64_t startMs = span.value("start_time", static_cast<int64_t>(0)) - baseEpochMs;
            const int64_t endMs = span.value("end_time", static_cast<int64_t>(0)) - baseEpochMs;
            view.startMs = startMs > 0 ? static_cast<uint64_t>(startMs) : 0;
            view.endMs = endMs > 0 ? static_cast<uint64_t>(endMs) : 0;
            views.push_back(std::move(view));
        }
    }
    std::sort(views.begin(), views.end(), [](const common::SpanView& lhs, const common::SpanView& rhs) {
        return lhs.startMs < rhs.startMs;
    });
    return views;
}

void TaskTraceManager::RecordExternalSpan(const std::string& taskId, const std::string& stepId,
                                          const std::string& type, const SteadyTime& startTs, const SteadyTime& endTs)
{
    {
        std::lock_guard<std::mutex> lock(mutex_);
        externalSpans_[taskId].push_back(ExternalSpan{stepId, type, startTs, endTs});
    }
    // 转发给 capi（Rust 内核的统一账本），steady → epoch 换算。
    jiuwen::shim::ErrorSlot err;
    openjiuwen_trace_record_external_span(jiuwen::shim::Sv(taskId), jiuwen::shim::Sv(stepId),
                                          jiuwen::shim::Sv(type), SteadyToEpochMs(startTs),
                                          SteadyToEpochMs(endTs), err.ptr());
}

void TaskTraceManager::FlushToSidecar(const std::string& taskId) const
{
    std::vector<FlushCallback> flushers;
    {
        std::lock_guard<std::mutex> lock(mutex_);
        flushers = sidecarFlushers_;
    }
    for (const auto& flusher : flushers) {
        if (flusher) {
            flusher(taskId);
        }
    }
}

TaskTraceManager::TaskSummary TaskTraceManager::SummarizeTask(const std::string& taskId)
{
    TaskSummary summary;
    for (const auto& trace : GetTaskTraces(taskId)) {
        if (trace == nullptr) {
            continue;
        }
        const int64_t duration = trace->DurationMs();
        switch (trace->type) {
            case TraceType::PLAN:
                summary.planTimeMs += duration;
                summary.planMaxMs = std::max(summary.planMaxMs, duration);
                summary.planCount += 1;
                break;
            case TraceType::OBSERVE:
                summary.observeTimeMs += duration;
                summary.observeMaxMs = std::max(summary.observeMaxMs, duration);
                summary.observeCount += 1;
                break;
            case TraceType::INTENT_RECOGNITION:
                summary.intentTimeMs += duration;
                break;
            case TraceType::COMMAND_REWRITE:
                summary.rewriteTimeMs += duration;
                break;
            case TraceType::SUMMARY:
                summary.summaryTimeMs += duration;
                break;
            case TraceType::TOOL:
                summary.toolTimeMs += duration;
                summary.toolMaxMs = std::max(summary.toolMaxMs, duration);
                summary.toolCount += 1;
                break;
            case TraceType::EMBEDDING:
                summary.embeddingTimeMs += duration;
                break;
            default:
                break;
        }
    }
    summary.planAvgMs = summary.planCount > 0 ? static_cast<double>(summary.planTimeMs) / summary.planCount : 0.0;
    summary.observeAvgMs =
        summary.observeCount > 0 ? static_cast<double>(summary.observeTimeMs) / summary.observeCount : 0.0;
    summary.toolAvgMs = summary.toolCount > 0 ? static_cast<double>(summary.toolTimeMs) / summary.toolCount : 0.0;
    // token 统计：读取流事件面账本的快照（llm_usage chunk 累计，见文件头）。
    const jiuwen::shim::LlmUsageStats usage = jiuwen::shim::TakeLlmUsage(taskId);
    summary.promptTokens = usage.promptTokens;
    summary.completionTokens = usage.completionTokens;
    summary.totalTokens = usage.TotalTokens();
    summary.promptTokensMax = usage.promptTokensMax;
    summary.completionTokensMax = usage.completionTokensMax;
    return summary;
}

} // namespace common
