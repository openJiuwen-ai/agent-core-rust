/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2025-2025. All rights reserved.
 */

#ifndef JIUWEN_LITE_AGENTS_TRACETYPE_H
#define JIUWEN_LITE_AGENTS_TRACETYPE_H
namespace common {
enum class TraceType {
    PLAN,
    INTENT_RECOGNITION,
    COMMAND_REWRITE,
    OBSERVE,
    SUMMARY,
    TOOL,
    EMBEDDING,
    WORKFLOW,
    COMPONENT
};
}
#endif // JIUWEN_LITE_AGENTS_TRACETYPE_H
