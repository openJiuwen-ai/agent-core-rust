/*
  * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
  */
#ifndef JIUWEN_LITE_AGENTS_ANYVALUE_H
#define JIUWEN_LITE_AGENTS_ANYVALUE_H

#include <iostream>
#include <variant>
#include <vector>
#include <map>
#include <unordered_map>
#include <string>
#include <memory>
#include <cstdint>
#include <stdexcept>
#include <optional>
#include <any>

#if defined(__GNUC__) || defined(__clang__)
#define SET_VISIBLE __attribute__((visibility("default")))
#else
#define SET_VISIBLE
#endif

namespace jiuwen {

class JsonString {
public:
    JsonString() = default;

    JsonString(const char* s) : data_(s)
    {
    }

    JsonString(const std::string& s) : data_(s)
    {
    }

    JsonString(std::string&& s) : data_(std::move(s))
    {
    }

    JsonString(const JsonString& other) = default;

    JsonString(JsonString&& other) noexcept : data_(std::move(other.data_))
    {
    }

    JsonString& operator=(const JsonString& other) = default;

    JsonString& operator=(JsonString&& other) noexcept
    {
        if (this != &other) {
            data_ = std::move(other.data_);
        }
        return *this;
    }

    ~JsonString() = default;

    const std::string& str() const
    {
        return data_;
    }

    std::string& str()
    {
        return data_;
    }

    const char* c_str() const
    {
        return data_.c_str();
    }

    void clear()
    {
        data_.clear();
    }

    bool operator==(const JsonString& other) const
    {
        return data_ == other.data_;
    }

    bool operator!=(const JsonString& other) const
    {
        return data_ != other.data_;
    }

    bool operator<(const JsonString& other) const
    {
        return data_ < other.data_;
    }

    bool operator==(const std::string& other) const
    {
        return data_ == other;
    }

    bool operator!=(const std::string& other) const
    {
        return data_ != other;
    }

    friend std::ostream& operator<<(std::ostream& os, const JsonString& js)
    {
        os << js.data_;
        return os;
    }

private:
    std::string data_;
};

struct BaseMessage;
struct ToolInfo;
class AnyValue;

class AnyValueError : public std::runtime_error {
public:
    explicit AnyValueError(const std::string& message) : std::runtime_error("[AnyValueError] " + message)
    {
    }
};

using VectorAnyValue = std::vector<AnyValue>;
using StringUnorderedMap = std::unordered_map<std::string, AnyValue>;
using StringStringUnorderedMap = std::unordered_map<std::string, std::string>;
using StringCharPtrUnorderedMap = std::unordered_map<std::string, const char*>;
using StringStringMap = std::map<std::string, std::string>;
using StringMap = std::map<std::string, AnyValue>;
using StringCharPtrMap = std::map<std::string, const char*>;
using VectorString = std::vector<std::string>;
using VectorCharPtr = std::vector<const char*>;
using VectorToolInfo = std::vector<jiuwen::ToolInfo>;
using VectorStringAnyUnorderedMap = std::vector<std::unordered_map<std::string, jiuwen::AnyValue>>;
using VectorStringStringUnorderedMap = std::vector<std::unordered_map<std::string, std::string>>;

using AnyValueBase = std::variant<std::nullptr_t, bool, char, unsigned char, wchar_t, const char*, char*,
                 int32_t, uint32_t, int64_t, uint64_t,
                 float, double, std::string, JsonString, VectorAnyValue,
                 StringUnorderedMap, std::shared_ptr<jiuwen::BaseMessage>,
                 std::vector<std::shared_ptr<jiuwen::BaseMessage>>, StringStringUnorderedMap, StringCharPtrUnorderedMap,
                 StringStringMap, StringCharPtrMap, VectorString, VectorCharPtr, StringMap,
                 std::unordered_map<std::string, std::unordered_map<std::string, jiuwen::AnyValue>>, VectorToolInfo,
                 VectorStringAnyUnorderedMap, VectorStringStringUnorderedMap, std::shared_ptr<std::any>>;

enum class Type {
    Null,
    Bool,
    Char,
    UnsignedChar,
    WCharT,
    CharPtr,
    ConstCharPtr,
    Int32,
    UInt32,
    Int64,
    UInt64,
    SizeT,
    Float,
    Double,
    String,
    JsonString,
    VectorAnyValue,
    StringUnorderedMap,
    BaseMessagePtr,
    VectorBaseMessagePtr,
    StringStringUnorderedMap,
    StringCharPtrUnorderedMap,
    StringStringMap,
    StringCharPtrMap,
    VectorString,
    VectorCharPtr,
    StringMap,
    NestedStringAnyValueUnorderedMap,
    VectorToolInfo,
    VectorStringAnyUnorderedMap,
    VectorStringStringUnorderedMap,
    AnyPtr
};

class SET_VISIBLE AnyValue {
public:
    AnyValue();
    ~AnyValue();
    AnyValue(const AnyValue& other);
    AnyValue& operator=(const AnyValue& other);
    AnyValue(AnyValue&&);
    AnyValue& operator=(AnyValue&&);

    explicit AnyValue(std::nullptr_t);

    explicit AnyValue(bool v);

    explicit AnyValue(char v);

    explicit AnyValue(unsigned char v);

    explicit AnyValue(wchar_t v);

    explicit AnyValue(int32_t v);

    explicit AnyValue(uint32_t v);

    explicit AnyValue(int64_t v);

    explicit AnyValue(uint64_t v);

    explicit AnyValue(float v);

    explicit AnyValue(double v);

    explicit AnyValue(const char* s);

    explicit AnyValue(const std::string& s);

    explicit AnyValue(std::string&& s);

    explicit AnyValue(JsonString js);

    explicit AnyValue(VectorAnyValue vecotr);

    explicit AnyValue(StringUnorderedMap map);

    explicit AnyValue(std::unordered_map<std::string, std::unordered_map<std::string, jiuwen::AnyValue>> map);

    explicit AnyValue(std::vector<std::shared_ptr<jiuwen::BaseMessage>> baseMessages);

    explicit AnyValue(VectorToolInfo tools);

    explicit AnyValue(StringStringUnorderedMap map);

    explicit AnyValue(StringCharPtrUnorderedMap map);

    explicit AnyValue(StringStringMap map);

    explicit AnyValue(StringMap map);

    explicit AnyValue(StringCharPtrMap map);

    explicit AnyValue(VectorString vec);

    explicit AnyValue(VectorCharPtr vec);

    explicit AnyValue(VectorStringAnyUnorderedMap vec);

    explicit AnyValue(VectorStringStringUnorderedMap vec);

    explicit AnyValue(std::shared_ptr<std::any> s);

    inline bool has_value() const
    {
        return !is_null();
    }

    Type type() const;
    std::string typeName() const;

    inline bool is_null() const
    {
        return std::holds_alternative<std::nullptr_t>(value_);
    }
    inline bool is_bool() const
    {
        return std::holds_alternative<bool>(value_);
    }
    inline bool is_char() const
    {
        return std::holds_alternative<char>(value_);
    }
    inline bool is_unsigned_char() const
    {
        return std::holds_alternative<unsigned char>(value_);
    }
    inline bool is_wchar_t() const
    {
        return std::holds_alternative<wchar_t>(value_);
    }
    inline bool is_const_char_ptr() const
    {
        return std::holds_alternative<const char*>(value_);
    }
    inline bool is_int32() const
    {
        return std::holds_alternative<int32_t>(value_);
    }
    inline bool is_uint32() const
    {
        return std::holds_alternative<uint32_t>(value_);
    }
    inline bool is_int64() const
    {
        return std::holds_alternative<int64_t>(value_);
    }
    inline bool is_uint64() const
    {
        return std::holds_alternative<uint64_t>(value_);
    }
    inline bool is_float() const
    {
        return std::holds_alternative<float>(value_);
    }
    inline bool is_double() const
    {
        return std::holds_alternative<double>(value_);
    }
    inline bool is_string() const
    {
        return std::holds_alternative<std::string>(value_);
    }

    inline bool is_json_string() const
    {
        return std::holds_alternative<JsonString>(value_);
    }

    inline bool is_string_unordered_map() const
    {
        return std::holds_alternative<StringUnorderedMap>(value_);
    }

    inline bool is_vector_base_messages() const
    {
        return std::holds_alternative<std::vector<std::shared_ptr<jiuwen::BaseMessage>>>(value_);
    }

    inline bool is_vector_toolInfo() const
    {
        return std::holds_alternative<VectorToolInfo>(value_);
    }

    inline bool is_unordered_map_string_string() const
    {
        return std::holds_alternative<std::unordered_map<std::string, std::string>>(value_);
    }

    inline bool is_unordered_map_string_const_char() const
    {
        return std::holds_alternative<std::unordered_map<std::string, const char*>>(value_);
    }

    inline bool is_map_string_string() const
    {
        return std::holds_alternative<std::map<std::string, std::string>>(value_);
    }

    inline bool is_map_string_const_char() const
    {
        return std::holds_alternative<std::map<std::string, const char*>>(value_);
    }

    inline bool is_vector_anyvalue() const
    {
        return std::holds_alternative<std::vector<AnyValue>>(value_);
    }

    inline bool is_vector_string() const
    {
        return std::holds_alternative<std::vector<std::string>>(value_);
    }

    inline bool is_vector_const_char() const
    {
        return std::holds_alternative<std::vector<const char*>>(value_);
    }

    inline bool is_string_map() const
    {
        return std::holds_alternative<StringMap>(value_);
    }

    inline bool is_any_ptr() const
    {
        return std::holds_alternative<std::shared_ptr<std::any>>(value_);
    }

    const AnyValueBase& getValue() const
    {
        return value_;
    }
    AnyValueBase& getValue()
    {
        return value_;
    }

    template <typename T>
    inline std::optional<T> get() const
    {
        if (auto ptr = std::get_if<T>(&value_)) {
            return *ptr;
        }
        return std::nullopt;
    }

    template <typename T>
    inline std::optional<const T*> get_ptr() const
    {
        if (auto ptr = std::get_if<T>(&value_)) {
            return ptr;
        }
        return std::nullopt;
    }

    template <typename T>
    inline std::optional<T*> get_ptr()
    {
        if (auto ptr = std::get_if<T>(&value_)) {
            return ptr;
        }
        return std::nullopt;
    }

    template <typename T>
    inline std::optional<T*> get_mutable_ptr()
    {
        if (auto ptr = std::get_if<T>(&value_)) {
            return ptr;
        }
        return std::nullopt;
    }

private:
    AnyValueBase value_;
};

}  // namespace jiuwen

#endif  // JIUWEN_LITE_AGENTS_ANYVALUE_H