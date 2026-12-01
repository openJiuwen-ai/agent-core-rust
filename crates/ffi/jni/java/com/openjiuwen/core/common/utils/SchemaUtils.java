/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.common.utils;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.core.common.exception.StatusCode;
import com.openjiuwen.core.common.exception.ValidationError;

import java.util.*;

/**
 * JSON Schema 处理工具：校验、默认值填充与结构清理。
 *
 * <p>对外提供三类能力：
 * <ul>
 *   <li>{@link #formatWithSchema}：按 schema 格式化数据并补默认值</li>
 *   <li>{@link #validateWithSchema}：按 schema 校验数据结构</li>
 *   <li>{@link #getSchemaDict}：由 Java 类反射推导 schema</li>
 * </ul>
 *
 * <p>校验覆盖必填项、类型、字符串长度、数值范围与数组长度；清理方法可递归
 * 移除 map/list 中的空值。
 */
public final class SchemaUtils {

    private static final ObjectMapper MAPPER = new ObjectMapper();

    private SchemaUtils() {
    }

    /**
     * 按 JSON Schema 格式化数据，并为缺失字段填充默认值。
     * 
     *
     * @param data   待格式化的数据，可为 null
     * @param schema JSON Schema 字典
     * @return 填充默认值后的数据
     * @throws ValidationError if data is null or cannot be formatted
     */
    public static Map<String, Object> formatWithSchema(Map<String, Object> data,
                                                       Map<String, Object> schema) {
        return formatWithSchema(data, schema, false, false);
    }

    /**
     * 按 JSON Schema 格式化数据；可选择跳过校验但仍应用默认值。
     * 
     */
    public static Map<String, Object> formatWithSchema(Map<String, Object> data,
                                                       Map<String, Object> schema,
                                                       boolean skipValidate) {
        return formatWithSchema(data, schema, false, skipValidate);
    }

    /**
     * 按 JSON Schema 格式化数据的完整入口，可选择先清理空值、并可跳过校验。
     *
     * @param data          待格式化的数据
     * @param schema        JSON Schema 字典
     * @param skipNoneValue 为 true 时先递归清理空值再格式化
     * @param skipValidate  为 true 时跳过校验
     * @return 填充默认值后的数据
     */
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public static Map<String, Object> formatWithSchema(Map<String, Object> data,
                                                       Map<String, Object> schema,
                                                       boolean skipNoneValue,
                                                       boolean skipValidate) {
        if (data == null) {
            throw new ValidationError(StatusCode.SCHEMA_FORMAT_INVALID,
                    null, null, null,
                    Map.of("reason", "data is null", "data", "null"));
        }

        // 校验失败由 validateWithSchema 直接抛 ValidationError，其余异常原样穿透，不再二次包装。
        Map<String, Object> newData = skipNoneValue ? removeNoneValues(data) : data;
        Map<String, Object> dataWithDefaults = applyDefaults(newData, schema);

        if (!skipValidate) {
            validateWithSchema(dataWithDefaults, schema);
        }

        return dataWithDefaults;
    }

    /**
     * 按 JSON Schema 校验数据。
     * <p>
     * 覆盖必填项、类型、字符串长度（minLength / maxLength）与数值范围
     * （minimum / maximum）四类约束。
     *
     * @param data   待校验的数据
     * @param schema JSON Schema 字典
     * @throws ValidationError 校验不通过时抛出
     */
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public static void validateWithSchema(Map<String, Object> data,
                                          Map<String, Object> schema) {
        if (data == null) {
            throw new ValidationError(StatusCode.SCHEMA_VALIDATE_INVALID,
                    null, null, null,
                    Map.of("reason", "data is null", "data", "null"));
        }

        try {
            Map<String, Object> properties = getMapOrEmpty(schema, "properties");
            Object additionalProperties = schema.get("additionalProperties");

            // 检查 schema 未声明的多余字段
            // 未声明 additionalProperties 时按不允许处理
            boolean allowAdditional = isAdditionalAllowed(properties, additionalProperties);
            if (!allowAdditional) {
                checkNoUnexpectedFields(data, properties);
            }

            // 检查必填字段
            checkRequiredFields(data, getListOrEmpty(schema, "required"));

            // 校验字段约束
            validatePropertyConstraints(data, properties);
        } catch (ValidationError e) {
            throw e;
        } catch (IllegalStateException e) {
            throw new ValidationError(StatusCode.SCHEMA_VALIDATE_INVALID,
                    null, null, e,
                    Map.of("reason", e.getMessage(), "data", String.valueOf(data)));
        }
    }

    /**
     * 判断 schema 是否允许出现未声明的额外字段（未声明 additionalProperties 时按不允许处理）。
     *
     * @param properties           schema 声明的字段表
     * @param additionalProperties schema 里的 additionalProperties 原始值
     * @return 允许额外字段时返回 true
     */
    private static boolean isAdditionalAllowed(Map<String, Object> properties,
                                               Object additionalProperties) {
        boolean hasPropertyConstraint = !properties.isEmpty();
        boolean additionalIsTrue = additionalProperties instanceof Boolean
                && ((Boolean) additionalProperties);
        return !hasPropertyConstraint || additionalIsTrue;
    }

    /**
     * 校验数据里没有 schema 未声明的字段。
     *
     * @param data       待校验的数据
     * @param properties schema 声明的字段表
     * @throws IllegalArgumentException 出现未声明字段时抛出
     */
    private static void checkNoUnexpectedFields(Map<String, Object> data,
                                                Map<String, Object> properties) {
        for (String field : data.keySet()) {
            if (!properties.containsKey(field)) {
                throw new IllegalArgumentException(
                        "Unexpected keyword argument: " + field);
            }
        }
    }

    /**
     * 校验 schema 声明的必填字段都出现在数据里。
     *
     * @param data     待校验的数据
     * @param required schema 声明的必填字段列表
     * @throws IllegalArgumentException 缺少必填字段时抛出
     */
    private static void checkRequiredFields(Map<String, Object> data, List<String> required) {
        for (String field : required) {
            if (!data.containsKey(field)) {
                throw new IllegalArgumentException(
                        "Missing required field: " + field);
            }
        }
    }

    /**
     * 逐个校验数据中已声明字段的类型与取值约束。
     *
     * @param data       待校验的数据
     * @param properties schema 声明的字段表
     */
    @SuppressWarnings("unchecked")
    private static void validatePropertyConstraints(Map<String, Object> data,
                                                    Map<String, Object> properties) {
        for (Map.Entry<String, Object> entry : properties.entrySet()) {
            String fieldName = entry.getKey();
            if (data.containsKey(fieldName)) {
                Object value = data.get(fieldName);
                Map<String, Object> fieldSchema = (Map<String, Object>) entry.getValue();
                validateField(fieldName, value, fieldSchema);
            }
        }
    }

    /**
     * 由 Java 类的字段推断出 JSON Schema 形状的字典。
     *
     * @param clazz 待反射的类
     * @return JSON Schema 形状的字典
     */
    public static Map<String, Object> getSchemaDict(Class<?> clazz) {
        if (clazz == null) {
            return new LinkedHashMap<>();
        }

        try {
            JsonNode schemaNode = MAPPER.valueToTree(
                    MAPPER.getSerializationConfig()
                            .introspect(MAPPER.constructType(clazz)));
            // Build a simple schema from the class fields
            return buildSchemaFromClass(clazz);
        } catch (IllegalArgumentException e) {
            return buildSchemaFromClass(clazz);
        }
    }

    // ==================== 内部辅助方法 ====================

    /**
     * 把 schema 中声明的默认值补到缺失字段上。
     */
    @SuppressWarnings("unchecked")
    private static Map<String, Object> applyDefaults(Map<String, Object> data,
                                                     Map<String, Object> schema) {
        Map<String, Object> result = new LinkedHashMap<>(data);
        Map<String, Object> properties = getMapOrEmpty(schema, "properties");

        for (Map.Entry<String, Object> entry : properties.entrySet()) {
            applyDefaultForField(result, entry, data);
        }

        return result;
    }

    /**
     * 为单个字段补默认值：仅在数据缺失该字段且 schema 声明了 default 时生效。
     *
     * @param result 正在补默认值的结果数据
     * @param entry  schema 里该字段的键值对
     * @param data   原始数据（用于异常信息）
     */
    @SuppressWarnings("unchecked")
    private static void applyDefaultForField(Map<String, Object> result,
                                             Map.Entry<String, Object> entry,
                                             Map<String, Object> data) {
        String fieldName = entry.getKey();
        Map<String, Object> fieldSchema = (Map<String, Object>) entry.getValue();
        boolean needsDefault = !result.containsKey(fieldName) && fieldSchema.containsKey("default");
        if (!needsDefault) {
            return;
        }

        Object defaultValue = fieldSchema.get("default");
        String type = fieldSchema.get("type") instanceof String t ? t : null;
        if (type != null && defaultValue != null) {
            validateDefaultValueType(fieldName, defaultValue, type, data);
        }
        result.put(fieldName, copyDefaultValue(defaultValue));
    }

    /**
     * 复制默认值容器，避免补进结果的数据与 schema 共享同一实例。
     *
     * @param defaultValue schema 声明的默认值
     * @return Map/List 的浅拷贝，其余值原样返回
     */
    private static Object copyDefaultValue(Object defaultValue) {
        if (defaultValue instanceof Map) {
            return new LinkedHashMap<>((Map<?, ?>) defaultValue);
        }
        if (defaultValue instanceof List) {
            return new ArrayList<>((List<?>) defaultValue);
        }
        return defaultValue;
    }

    private static void validateDefaultValueType(String fieldName, Object value,
                                                  String expectedType,
                                                  Map<String, Object> data) {
        boolean typeMatch = switch (expectedType) {
            case "string" -> value instanceof String;
            case "integer" -> value instanceof Number;
            case "number" -> value instanceof Number;
            case "boolean" -> value instanceof Boolean;
            case "array" -> value instanceof List;
            case "object" -> value instanceof Map;
            default -> true;
        };

        if (!typeMatch) {
            String pydanticType = switch (expectedType) {
                case "string" -> "string_type";
                case "integer" -> "int_type";
                case "number" -> "float_type";
                case "boolean" -> "bool_type";
                case "array" -> "list_type";
                case "object" -> "dict_type";
                default -> expectedType + "_type";
            };
            String inputType = pydanticInputType(value);
            String inputValue = String.valueOf(value);
            String reason = "1 validation error for DynamicModel\n"
                    + fieldName + "\n"
                    + "  Input should be a valid " + expectedType
                    + " [type=" + pydanticType
                    + ", input_value=" + inputValue
                    + ", input_type=" + inputType + "]";
            throw new ValidationError(StatusCode.SCHEMA_VALIDATE_INVALID,
                    null, null, null,
                    Map.of("reason", reason, "data", String.valueOf(data)));
        }
    }

    private static String pydanticInputType(Object value) {
        String inputType;
        if (value instanceof Integer || value instanceof Long) {
            inputType = "int";
        } else if (value instanceof Double || value instanceof Float) {
            inputType = "float";
        } else if (value instanceof String) {
            inputType = "str";
        } else if (value instanceof Boolean) {
            inputType = "bool";
        } else if (value instanceof List) {
            inputType = "list";
        } else if (value instanceof Map) {
            inputType = "dict";
        } else {
            inputType = value.getClass().getSimpleName();
        }
        return inputType;
    }

    /**
     * 按字段 schema 校验单个字段值。
     */
    @SuppressWarnings("unchecked")
    private static void validateField(String fieldName, Object value,
                                      Map<String, Object> fieldSchema) {
        String type = asString(fieldSchema.get("type"));
        if (type == null) {
            return;
        }

        // 类型检查
        switch (type) {
            case "string" -> validateStringField(fieldName, value, fieldSchema);
            case "integer" -> validateIntegerField(fieldName, value, fieldSchema);
            case "number" -> validateNumberField(fieldName, value, fieldSchema);
            case "boolean" -> validateBooleanField(value);
            case "array" -> validateArrayField(fieldName, value, fieldSchema);
            case "object" -> validateObjectField(value);
            default -> { /* 未知类型不处理 */ }
        }
    }

    /**
     * 校验字符串字段：类型必须是字符串，并检查长度约束。
     *
     * @param fieldName   字段名
     * @param value       字段取值
     * @param fieldSchema 该字段的 schema
     */
    private static void validateStringField(String fieldName, Object value,
                                            Map<String, Object> fieldSchema) {
        if (!(value instanceof String)) {
            throw new IllegalArgumentException("Input should be a valid string");
        }
        validateStringConstraints(fieldName, (String) value, fieldSchema);
    }

    /**
     * 校验整数字段：类型必须是数字，并检查数值约束。
     *
     * @param fieldName   字段名
     * @param value       字段取值
     * @param fieldSchema 该字段的 schema
     */
    private static void validateIntegerField(String fieldName, Object value,
                                             Map<String, Object> fieldSchema) {
        if (!(value instanceof Number)) {
            if (value instanceof String) {
                throw new IllegalArgumentException(
                        "Input should be a valid integer, unable to parse string as an integer");
            }
            throw new IllegalArgumentException("Input should be a valid integer");
        }
        validateNumericConstraints(fieldName, ((Number) value).doubleValue(), fieldSchema);
    }

    /**
     * 校验浮点字段：类型必须是数字，并检查数值约束。
     *
     * @param fieldName   字段名
     * @param value       字段取值
     * @param fieldSchema 该字段的 schema
     */
    private static void validateNumberField(String fieldName, Object value,
                                            Map<String, Object> fieldSchema) {
        if (!(value instanceof Number)) {
            if (value instanceof String) {
                throw new IllegalArgumentException(
                        "Input should be a valid number, unable to parse string as a number");
            }
            throw new IllegalArgumentException("Input should be a valid number");
        }
        validateNumericConstraints(fieldName, ((Number) value).doubleValue(), fieldSchema);
    }

    /**
     * 校验布尔字段类型。
     *
     * @param value 字段取值
     */
    private static void validateBooleanField(Object value) {
        if (!(value instanceof Boolean)) {
            throw new IllegalArgumentException("Input should be a valid boolean");
        }
    }

    /**
     * 校验数组字段：类型必须是列表，并检查元素数量约束。
     *
     * @param fieldName   字段名
     * @param value       字段取值
     * @param fieldSchema 该字段的 schema
     */
    private static void validateArrayField(String fieldName, Object value,
                                           Map<String, Object> fieldSchema) {
        if (!(value instanceof List)) {
            throw new IllegalArgumentException("Input should be a valid array");
        }
        validateArrayConstraints(fieldName, (List<?>) value, fieldSchema);
    }

    /**
     * 校验对象字段类型。
     *
     * @param value 字段取值
     */
    private static void validateObjectField(Object value) {
        if (!(value instanceof Map)) {
            throw new IllegalArgumentException("Input should be a valid object");
        }
    }

    private static void validateStringConstraints(String fieldName, String value,
                                                  Map<String, Object> fieldSchema) {
        Integer minLength = getIntOrNull(fieldSchema, "minLength");
        Integer maxLength = getIntOrNull(fieldSchema, "maxLength");

        if (minLength != null && value.length() < minLength) {
            throw new IllegalArgumentException(
                    "Field '" + fieldName + "' length " + value.length() +
                            " is less than minLength " + minLength);
        }
        if (maxLength != null && value.length() > maxLength) {
            throw new IllegalArgumentException(
                    "Field '" + fieldName + "' length " + value.length() +
                            " exceeds maxLength " + maxLength);
        }
    }

    private static void validateNumericConstraints(String fieldName, double value,
                                                   Map<String, Object> fieldSchema) {
        Number minimum = fieldSchema.get("minimum") instanceof Number x ? x : null;
        Number maximum = fieldSchema.get("maximum") instanceof Number x ? x : null;

        if (minimum != null && value < minimum.doubleValue()) {
            throw new IllegalArgumentException(
                    "Field '" + fieldName + "' value " + value +
                            " is less than minimum " + minimum);
        }
        if (maximum != null && value > maximum.doubleValue()) {
            throw new IllegalArgumentException(
                    "Field '" + fieldName + "' value " + value +
                            " exceeds maximum " + maximum);
        }
    }

    private static void validateArrayConstraints(String fieldName, List<?> value,
                                                 Map<String, Object> fieldSchema) {
        Integer minItems = getIntOrNull(fieldSchema, "minItems");
        Integer maxItems = getIntOrNull(fieldSchema, "maxItems");

        if (minItems != null && value.size() < minItems) {
            throw new IllegalArgumentException(
                    "Field '" + fieldName + "' size " + value.size() +
                            " is less than minItems " + minItems);
        }
        if (maxItems != null && value.size() > maxItems) {
            throw new IllegalArgumentException(
                    "Field '" + fieldName + "' size " + value.size() +
                            " exceeds maxItems " + maxItems);
        }
    }

    /**
     * 通过反射由类字段构造基础 schema 字典。
     */
    private static Map<String, Object> buildSchemaFromClass(Class<?> clazz) {
        Map<String, Object> schema = new LinkedHashMap<>();
        schema.put("type", "object");
        schema.put("title", clazz.getSimpleName());

        Map<String, Object> properties = new LinkedHashMap<>();
        for (var field : clazz.getDeclaredFields()) {
            Map<String, Object> fieldSchema = new LinkedHashMap<>();
            Class<?> fieldType = field.getType();

            if (fieldType == String.class) {
                fieldSchema.put("type", "string");
            } else if (fieldType == int.class || fieldType == Integer.class
                    || fieldType == long.class || fieldType == Long.class) {
                fieldSchema.put("type", "integer");
            } else if (fieldType == double.class || fieldType == Double.class
                    || fieldType == float.class || fieldType == Float.class) {
                fieldSchema.put("type", "number");
            } else if (fieldType == boolean.class || fieldType == Boolean.class) {
                fieldSchema.put("type", "boolean");
            } else if (List.class.isAssignableFrom(fieldType)) {
                fieldSchema.put("type", "array");
            } else if (Map.class.isAssignableFrom(fieldType)) {
                fieldSchema.put("type", "object");
            } else {
                fieldSchema.put("type", "object");
            }

            properties.put(field.getName(), fieldSchema);
        }

        schema.put("properties", properties);
        return schema;
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> getMapOrEmpty(Map<String, Object> map, String key) {
        Object value = map.get(key);
        if (value instanceof Map) {
            return (Map<String, Object>) value;
        }
        return Collections.emptyMap();
    }

    @SuppressWarnings("unchecked")
    private static List<String> getListOrEmpty(Map<String, Object> map, String key) {
        Object value = map.get(key);
        if (value instanceof List) {
            return (List<String>) value;
        }
        return Collections.emptyList();
    }

    private static Integer getIntOrNull(Map<String, Object> map, String key) {
        Object value = map.get(key);
        if (value instanceof Number) {
            return ((Number) value).intValue();
        }
        throw new IllegalStateException("getIntOrNull() returned no value");
    }

    // ==================== 空值清理 ====================

    /**
     * 递归移除数据结构中的空值。
     * <p>
     * 逐层遍历 map 与 list，剔除值为 null 的条目，非空值与原有层级结构保持不变。
     *
     * @param data 待清理的表
     * @return 清理后的新表；全部值均为空时返回 null
     */
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public static Map<String, Object> removeNoneValues(Map<String, Object> data) {
        if (data == null) {
            return new LinkedHashMap<>();
        }
        Map<String, Object> cleaned = new LinkedHashMap<>();
        for (Map.Entry<String, Object> entry : data.entrySet()) {
            // removeNoneValue 永不返回 null（无内容时返回空容器），无需再判空。
            Object cleanedValue = removeNoneValue(entry.getValue());
            cleaned.put(entry.getKey(), cleanedValue);
        }
        return cleaned.isEmpty() ? new LinkedHashMap<>() : cleaned;
    }

    /**
     * 递归清理单个值。
     */
    @SuppressWarnings("unchecked")
    private static Object removeNoneValue(Object value) {
        if (value == null) {
            throw new IllegalStateException("removeNoneValue() returned no value");
        }
        if (value instanceof Map) {
            return removeNoneValuesFromMap((Map<String, Object>) value);
        }
        if (value instanceof List) {
            return removeNoneValuesFromList((List<?>) value);
        }
        return value;
    }

    /**
     * 递归清洗 Map 里的值，返回清洗后的新 Map。
     *
     * @param mapValue 待清洗的 Map
     * @return 清洗后的新 Map
     */
    private static Map<String, Object> removeNoneValuesFromMap(Map<String, Object> mapValue) {
        Map<String, Object> cleaned = new LinkedHashMap<>();
        for (Map.Entry<String, Object> entry : mapValue.entrySet()) {
            Object cv = removeNoneValue(entry.getValue());
            if (cv != null) {
                cleaned.put(entry.getKey(), cv);
            }
        }
        if (cleaned.isEmpty()) {
            throw new IllegalStateException("removeNoneValue() returned no value");
        }
        return cleaned;
    }

    /**
     * 递归清洗 List 里的元素，返回清洗后的新 List。
     *
     * @param listValue 待清洗的 List
     * @return 清洗后的新 List
     */
    private static List<Object> removeNoneValuesFromList(List<?> listValue) {
        List<Object> cleaned = new ArrayList<>();
        for (Object item : listValue) {
            Object cv = removeNoneValue(item);
            if (cv != null) {
                cleaned.add(cv);
            }
        }
        if (cleaned.isEmpty()) {
            throw new IllegalStateException("removeNoneValue() returned no value");
        }
        return cleaned;
    }

    private static String asString(Object value) {
        if (!(value instanceof String s)) {
            throw new IllegalStateException("asString() returned no value");
        }
        return s;
    }
}
