/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 *
 * AnyValue 非 inline 成员的 shim 实现。
 * 头文件（jiuwen-lite/include/AnyValue.h）原样，不改动一行；
 * 本文件按原 jiuwen_core/src/common/datatype/AnyValue.cpp 的语义重建：
 * - 显式构造函数逐个初始化 variant 对应分支；
 * - AnyValue(const char*) 与原实现一致：拷贝为 std::string，不存指针；
 * - type()/typeName() 按 variant 下标映射（与 AnyValueBase 声明序一一对应）。
 * typeName 的字符串按原实现的命名风格重建（仅用于诊断日志，tvservice 不依赖精确值）。
 */
// 先拉全 ToolInfo（AnyValueBase 的 variant 含 vector<ToolInfo> 分支，
// 其 move-assign 的实例化要求 ToolInfo 完整；Tool.h → AgentStruct.h → AnyValue.h）。
#include "Tool.h"

namespace jiuwen {
namespace {

// AnyValueBase 声明序（30 个分支）→ Type 枚举。Type 里多出的 SizeT 在 variant 中无对应分支。
Type TypeFromIndex(std::size_t index)
{
    switch (index) {
        case 0: return Type::Null;                                  // std::nullptr_t
        case 1: return Type::Bool;                                  // bool
        case 2: return Type::Char;                                  // char
        case 3: return Type::UnsignedChar;                          // unsigned char
        case 4: return Type::WCharT;                                // wchar_t
        case 5: return Type::ConstCharPtr;                          // const char*
        case 6: return Type::CharPtr;                               // char*
        case 7: return Type::Int32;                                 // int32_t
        case 8: return Type::UInt32;                                // uint32_t
        case 9: return Type::Int64;                                 // int64_t
        case 10: return Type::UInt64;                               // uint64_t
        case 11: return Type::Float;                                // float
        case 12: return Type::Double;                               // double
        case 13: return Type::String;                               // std::string
        case 14: return Type::JsonString;                           // JsonString
        case 15: return Type::VectorAnyValue;                       // VectorAnyValue
        case 16: return Type::StringUnorderedMap;                   // StringUnorderedMap
        case 17: return Type::BaseMessagePtr;                       // shared_ptr<BaseMessage>
        case 18: return Type::VectorBaseMessagePtr;                 // vector<shared_ptr<BaseMessage>>
        case 19: return Type::StringStringUnorderedMap;             // StringStringUnorderedMap
        case 20: return Type::StringCharPtrUnorderedMap;            // StringCharPtrUnorderedMap
        case 21: return Type::StringStringMap;                      // StringStringMap
        case 22: return Type::StringCharPtrMap;                     // StringCharPtrMap
        case 23: return Type::VectorString;                         // VectorString
        case 24: return Type::VectorCharPtr;                        // VectorCharPtr
        case 25: return Type::StringMap;                            // StringMap
        case 26: return Type::NestedStringAnyValueUnorderedMap;     // 嵌套 unordered_map
        case 27: return Type::VectorToolInfo;                       // VectorToolInfo
        case 28: return Type::VectorStringAnyUnorderedMap;          // VectorStringAnyUnorderedMap
        case 29: return Type::VectorStringStringUnorderedMap;       // VectorStringStringUnorderedMap
        case 30: return Type::AnyPtr;                               // shared_ptr<any>
        default: return Type::Null;
    }
}

const char* TypeNameFromIndex(std::size_t index)
{
    switch (index) {
        case 0: return "nullptr_t";
        case 1: return "bool";
        case 2: return "char";
        case 3: return "unsigned char";
        case 4: return "wchar_t";
        case 5: return "const char*";
        case 6: return "char*";
        case 7: return "int32_t";
        case 8: return "uint32_t";
        case 9: return "int64_t";
        case 10: return "uint64_t";
        case 11: return "float";
        case 12: return "double";
        case 13: return "std::string";
        case 14: return "JsonString";
        case 15: return "std::vector<AnyValue>";
        case 16: return "std::unordered_map<std::string, AnyValue>";
        case 17: return "std::shared_ptr<BaseMessage>";
        case 18: return "std::vector<std::shared_ptr<BaseMessage>>";
        case 19: return "std::unordered_map<std::string, std::string>";
        case 20: return "std::unordered_map<std::string, const char*>";
        case 21: return "std::map<std::string, std::string>";
        case 22: return "std::map<std::string, const char*>";
        case 23: return "std::vector<std::string>";
        case 24: return "std::vector<const char*>";
        case 25: return "std::map<std::string, AnyValue>";
        case 26: return "std::unordered_map<std::string, std::unordered_map<std::string, AnyValue>>";
        case 27: return "std::vector<ToolInfo>";
        case 28: return "std::vector<std::unordered_map<std::string, AnyValue>>";
        case 29: return "std::vector<std::unordered_map<std::string, std::string>>";
        case 30: return "std::shared_ptr<std::any>";
        default: return "unknown";
    }
}

} // namespace

// 特殊成员：声明于头文件（非 inline），定义在此。语义与原实现一致（variant 的
// 默认构造落到首分支 nullptr_t；拷贝/移动即 variant 的拷贝/移动）。
AnyValue::AnyValue() = default;
AnyValue::~AnyValue() = default;
AnyValue::AnyValue(const AnyValue& other) = default;
AnyValue& AnyValue::operator=(const AnyValue& other) = default;
AnyValue::AnyValue(AnyValue&& other) = default;
AnyValue& AnyValue::operator=(AnyValue&& other) = default;

// 显式构造函数：按原实现的成员初始化方式逐一落地。
AnyValue::AnyValue(std::nullptr_t) : value_(nullptr) {}
AnyValue::AnyValue(bool v) : value_(v) {}
AnyValue::AnyValue(char v) : value_(v) {}
AnyValue::AnyValue(unsigned char v) : value_(v) {}
AnyValue::AnyValue(wchar_t v) : value_(v) {}
AnyValue::AnyValue(int32_t v) : value_(v) {}
AnyValue::AnyValue(uint32_t v) : value_(v) {}
AnyValue::AnyValue(int64_t v) : value_(v) {}
AnyValue::AnyValue(uint64_t v) : value_(v) {}
AnyValue::AnyValue(float v) : value_(v) {}
AnyValue::AnyValue(double v) : value_(v) {}
// 与原实现一致：const char* 拷贝为 std::string，不保留指针语义。
AnyValue::AnyValue(const char* s) : value_(std::string(s != nullptr ? s : "")) {}
AnyValue::AnyValue(const std::string& s) : value_(s) {}
AnyValue::AnyValue(std::string&& s) : value_(std::move(s)) {}
AnyValue::AnyValue(JsonString js) : value_(std::move(js)) {}
AnyValue::AnyValue(VectorAnyValue vecotr) : value_(std::move(vecotr)) {}
AnyValue::AnyValue(StringUnorderedMap map) : value_(std::move(map)) {}
AnyValue::AnyValue(std::unordered_map<std::string, std::unordered_map<std::string, jiuwen::AnyValue>> map)
    : value_(std::move(map)) {}
AnyValue::AnyValue(std::vector<std::shared_ptr<jiuwen::BaseMessage>> baseMessages)
    : value_(std::move(baseMessages)) {}
AnyValue::AnyValue(VectorToolInfo tools) : value_(std::move(tools)) {}
AnyValue::AnyValue(StringStringUnorderedMap map) : value_(std::move(map)) {}
AnyValue::AnyValue(StringCharPtrUnorderedMap map) : value_(std::move(map)) {}
AnyValue::AnyValue(StringStringMap map) : value_(std::move(map)) {}
AnyValue::AnyValue(StringMap map) : value_(std::move(map)) {}
AnyValue::AnyValue(StringCharPtrMap map) : value_(std::move(map)) {}
AnyValue::AnyValue(VectorString vec) : value_(std::move(vec)) {}
AnyValue::AnyValue(VectorCharPtr vec) : value_(std::move(vec)) {}
AnyValue::AnyValue(VectorStringAnyUnorderedMap vec) : value_(std::move(vec)) {}
AnyValue::AnyValue(VectorStringStringUnorderedMap vec) : value_(std::move(vec)) {}
AnyValue::AnyValue(std::shared_ptr<std::any> s) : value_(std::move(s)) {}

Type AnyValue::type() const
{
    return TypeFromIndex(value_.index());
}

std::string AnyValue::typeName() const
{
    return TypeNameFromIndex(value_.index());
}

} // namespace jiuwen
