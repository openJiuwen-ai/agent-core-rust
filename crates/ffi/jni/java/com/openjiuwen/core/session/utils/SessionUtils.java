/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.session.utils;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Session utility methods for nested path operations and dict manipulation.
 * <p>
 * Mirrors Python's {@code openjiuwen.core.session.utils}.
 */
public final class SessionUtils {
    private static final Pattern INDEX_PATTERN = Pattern.compile("\\[(-?\\d+)]|\\['([^']*)']");

    /** 表示"取不到值"的哨兵；避免在 helper 里 return null。 */
    private static final Object ABSENT = new Object();

    /** 嵌套路径导航结果：{@code container[key]} 即目标位置；{@code container} 为 null 表示导航失败。 */
    private record PathEntry(Object key, Object container) {
    }

    /** 导航失败（kept as a shared constant so helpers need no null return）。 */
    private static final PathEntry NOT_FOUND = new PathEntry(null, null);


    private static final int REGEX_MAX_LENGTH = 1000;
    private static final Pattern REF_PATTERN = Pattern.compile("\\$\\{([^{}]*)}");
    public static final String NESTED_PATH_SPLIT = ".";
    public static final String NESTED_PATH_LIST_SPLIT = "[";

    private SessionUtils() {
    }

    /**
     * Check if a string is a reference path like "${xxx.yyy}".
     */
    public static boolean isRefPath(String path) {
        return path != null && path.length() > 3 && path.startsWith("${") && path.endsWith("}");
    }

    /**
     * Extract the origin key from a reference structure.
     * e.g. "${start123.p2}" → "start123.p2"
     */
    public static String extractOriginKey(String key) {
        if (key == null || !key.contains("$")) {
            return key;
        }
        String sub = key.length() > REGEX_MAX_LENGTH ? key.substring(0, REGEX_MAX_LENGTH) : key;
        Matcher matcher = REF_PATTERN.matcher(sub);
        if (matcher.find()) {
            return matcher.group(1);
        }
        return key;
    }

    /**
     * Split a nested path into components.
     * e.g. "a.b.c[1].d" → ["a", "b", "c", 1, "d"]
     */
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public static List<Object> splitNestedPath(String nestedKey) {
        // 入参已是 String，instanceof 恒真，只需判 null。
        if (nestedKey == null) {
            return List.of();
        }
        if (!nestedKey.contains(NESTED_PATH_SPLIT)
                && !nestedKey.contains(NESTED_PATH_LIST_SPLIT)
                && !nestedKey.contains("['")) {
            return List.of();
        }
        List<Object> result = new ArrayList<>();
        String[] parts = nestedKey.split("\\.", -1);
        for (String part : parts) {
            if (!part.contains("[")) {
                result.add(part);
                continue;
            }
            String basePart = part.split("\\[")[0];
            if (!basePart.isEmpty()) {
                result.add(basePart);
            }
            appendIndexTokens(result, part);
        }
        return result;
    }

    /** 提取 [...] 里的下标或键，追加到结果列表；抽出来压平 splitNestedPath 的嵌套。 */
    private static void appendIndexTokens(List<Object> result, String part) {
        Matcher matcher = INDEX_PATTERN.matcher(part);
        while (matcher.find()) {
            if (matcher.group(1) != null) {
                result.add(Integer.parseInt(matcher.group(1)));
            } else if (matcher.group(2) != null) {
                result.add(matcher.group(2));
            }
        }
    }

    /**
     * Get a value by nested path from a source map.
     */
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public static Object getValueByNestedPath(String nestedKey, Map<String, Object> source) {
        PathEntry result = navigatePath(nestedKey, source, false);
        if (result.container() == null) {
            throw new IllegalStateException("getValueByNestedPath() returned no value");
        }
        Object container = result.container();
        Object key = result.key();
         {
            if (container instanceof List<?> list) {
                int index = toInt(key);
                if (index < 0) {
                    index = list.size() + index;
                }
                if (index >= 0 && index < list.size()) {
                    return list.get(index);
                }
                throw new IllegalStateException("getValueByNestedPath() returned no value");
            } else if (container instanceof Map<?, ?> map) {
                return map.get(key);
            }
            else {
                // 其余情况不处理
            }
            throw new IllegalStateException("getValueByNestedPath() returned no value");
        } 
    }

    /**
     * Navigate from root to the final path position.
     * Returns [key, container] where container[key] is the target.
     */
    public static Object[] rootToPath(String nestedPath, Object source, boolean createIfAbsent) {
        PathEntry entry = navigatePath(nestedPath, source, createIfAbsent);
        return new Object[]{entry.key(), entry.container()};
    }

    /** 内部实现：从 root 走到路径末端，返回 {@code key + 容器} 的 {@link PathEntry}。 */
    private static PathEntry navigatePath(String nestedPath, Object source, boolean createIfAbsent) {
        List<Object> paths = splitNestedPath(nestedPath);
        if (paths.isEmpty()) {
            return new PathEntry(nestedPath, source);
        }
        Object current = source;
        for (int i = 0; i < paths.size() - 1; i++) {
            current = descendPath(paths, i, current, createIfAbsent);
            if (current == ABSENT) {
                return NOT_FOUND;
            }
        }
        return finishPath(paths.get(paths.size() - 1), current, createIfAbsent);
    }

    /**
     * 中间层：按 {@code paths[index]} 从当前容器下钻一层。
     *
     * @param paths          路径分段列表
     * @param index          当前段下标（非最后一段）
     * @param current        当前容器
     * @param createIfAbsent 缺失时是否补建
     * @return 下一层容器；无法下钻时返回 {@link #ABSENT}
     */
    private static Object descendPath(List<Object> paths, int index, Object current, boolean createIfAbsent) {
        Object path = paths.get(index);
        if (path instanceof String strPath && current instanceof Map<?, ?> map) {
            return ensureMapChild(map, strPath, createIfAbsent, nextIsInteger(paths, index));
        }
        if (path instanceof Integer intPath && current instanceof List<?> list) {
            return ensureListChild(list, intPath, createIfAbsent);
        }
        return ABSENT;
    }

    /**
     * 最后一层：按最后一段路径定位目标位置。
     *
     * @param path           最后一段路径（String 键或 Integer 下标）
     * @param current        当前容器
     * @param createIfAbsent 缺失时是否补建
     * @return 目标位置的 {@link PathEntry}；容器类型不匹配时返回 {@link #NOT_FOUND}
     */
    private static PathEntry finishPath(Object path, Object current, boolean createIfAbsent) {
        if (path instanceof String strPath && current instanceof Map<?, ?> map) {
            return ensureMapLeaf(map, strPath, createIfAbsent);
        }
        if (path instanceof Integer intPath && current instanceof List<?> list) {
            return ensureListLeaf(list, intPath, createIfAbsent);
        }
        return NOT_FOUND;
    }

    /** 下一段路径是否是列表下标（决定缺失时补 List 还是 Map）。 */
    private static boolean nextIsInteger(List<Object> paths, int i) {
        return i + 1 < paths.size() && paths.get(i + 1) instanceof Integer;
    }

    /** Map 最后一层：缺失且允许创建时补空 Map，返回 {@code key + map}。 */
    @SuppressWarnings("unchecked")
    private static PathEntry ensureMapLeaf(Map<?, ?> map, String key, boolean createIfAbsent) {
        Map<Object, Object> writable = (Map<Object, Object>) map;
        if (!writable.containsKey(key)) {
            if (!createIfAbsent) {
                return NOT_FOUND;
            }
            writable.put(key, new LinkedHashMap<>());
        }
        return new PathEntry(key, map);
    }

    /** Map 中间层：缺失时按下一段类型补 List/Map，返回下一层容器。 */
    @SuppressWarnings("unchecked")
    private static Object ensureMapChild(Map<?, ?> map, String key, boolean createIfAbsent, boolean nextIsInteger) {
        Map<Object, Object> writable = (Map<Object, Object>) map;
        if (!writable.containsKey(key)) {
            if (!createIfAbsent) {
                return ABSENT;
            }
            writable.put(key, nextIsInteger ? new ArrayList<>() : new LinkedHashMap<>());
        }
        Object next = writable.get(key);
        if (!createIfAbsent && next == null) {
            return ABSENT;
        }
        return next;
    }

    /** List 最后一层：不足时补 null 占位，返回 {@code index + list}。 */
    @SuppressWarnings("unchecked")
    private static PathEntry ensureListLeaf(List<?> list, int index, boolean createIfAbsent) {
        List<Object> writable = (List<Object>) list;
        if (index >= writable.size()) {
            if (!createIfAbsent) {
                return NOT_FOUND;
            }
            while (writable.size() <= index) {
                writable.add(null);
            }
        }
        return new PathEntry(index, list);
    }

    /** List 中间层：不足时补 null 占位，返回下一层容器。 */
    @SuppressWarnings("unchecked")
    private static Object ensureListChild(List<?> list, int index, boolean createIfAbsent) {
        List<Object> writable = (List<Object>) list;
        if (index >= writable.size()) {
            if (!createIfAbsent) {
                return ABSENT;
            }
            while (writable.size() <= index) {
                writable.add(null);
            }
        }
        Object next = writable.get(index);
        if (!createIfAbsent && next == null) {
            return ABSENT;
        }
        return next;
    }


    /**
     * Update source dict by update dict.
     * Note: source is unnested structure, update keys may be nested.
     */
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    /** 待删除的 (键, 容器) 二元组。 */
    private record RemovedEntry(Object key, Object container) {
    }

    public static void updateDict(Map<String, Object> update, Map<String, Object> source, boolean ignoreDelete) {
        List<RemovedEntry> removed = new ArrayList<>();
        for (Map.Entry<String, Object> entry : update.entrySet()) {
            PathEntry result = navigatePath(entry.getKey(), source, true);
            Object currentKey = result.key();
            Object container = result.container();
            if (entry.getValue() == null && !ignoreDelete) {
                removed.add(new RemovedEntry(currentKey, container));
            } else {
                updateByKey(currentKey, entry.getValue(), container);
            }
        }
        if (!ignoreDelete) {
            for (RemovedEntry pair : removed) {
                deleteByKey(pair.key(), pair.container());
            }
        }
    }

    /**
     * Update source dict by update dict (default: don't ignore delete).
     */
    public static void updateDict(Map<String, Object> update, Map<String, Object> source) {
        updateDict(update, source, false);
    }

    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public static void updateByKey(Object key, Object newValue, Object source) {
        if (source instanceof Map) {
            updateMapValue(key, newValue, (Map<?, ?>) source);
            return;
        }
        if (source instanceof List<?> list && key instanceof Number number) {
            updateListValueByNumber(list, number, newValue);
        } else if (source instanceof List<?> list && key instanceof Integer index) {
            updateListValueByInteger(list, index, newValue);
        }
    }

    /**
     * Map 分支：新值与已有值同为 Map 时递归合并，否则直接覆盖。
     *
     * @param key      目标键
     * @param newValue 新值
     * @param map      被更新的 Map
     */
    @SuppressWarnings("unchecked")
    private static void updateMapValue(Object key, Object newValue, Map<?, ?> map) {
        Map<Object, Object> writable = (Map<Object, Object>) map;
        Object existing = map.get(key);
        Object expandedValue = expandNestedStructure(newValue);
        if (existing instanceof Map && expandedValue instanceof Map) {
            updateDict((Map<String, Object>) expandedValue, (Map<String, Object>) existing, false);
        } else {
            writable.put(key, expandedValue);
        }
    }

    /**
     * List 分支（Number 下标）：下标归一后越界即忽略，否则按 Map 合并或直接写入。
     *
     * @param list     被更新的 List
     * @param number   下标
     * @param newValue 新值
     */
    @SuppressWarnings("unchecked")
    private static void updateListValueByNumber(List<?> list, Number number, Object newValue) {
        List<Object> writable = (List<Object>) list;
        int index = normalizeListIndex(number.intValue(), list.size());
        if (index < 0 || index >= list.size()) {
            return;
        }

        Object existing = list.get(index);
        Object expandedValue = expandNestedStructure(newValue);
        if (existing instanceof Map && expandedValue instanceof Map) {
            updateDict((Map<String, Object>) expandedValue, (Map<String, Object>) existing, false);
        } else {
            writable.set(index, expandedValue);
        }
    }

    /**
     * List 分支（Integer 下标）：下标合法时按 Map 合并或展开后写入。
     *
     * @param list     被更新的 List
     * @param index    下标
     * @param newValue 新值
     */
    @SuppressWarnings("unchecked")
    private static void updateListValueByInteger(List<?> list, Integer index, Object newValue) {
        List<Object> writableList = (List<Object>) list;
        if (index >= 0 && index < writableList.size()) {
            Object existing = writableList.get(index);
            if (existing instanceof Map && newValue instanceof Map) {
                updateDict((Map<String, Object>) newValue, (Map<String, Object>) existing, false);
            } else {
                writableList.set(index, expandNestedStructure(newValue));
            }
        }
    }

    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public static void deleteByKey(Object key, Object source) {
        if (source instanceof Map map) {
            map.remove(key);
        } else if (source instanceof List<?> list && key instanceof Integer index) {
            @SuppressWarnings("unchecked")
            List<Object> writableList = (List<Object>) list;
            if (index >= 0 && index < writableList.size()) {
                writableList.set(index, null);
            }
        }
    else {
        // 其余情况不处理
    }
}

    /**
     * Expand nested structure.
     */
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public static Object expandNestedStructure(Object data) {
        if (data instanceof List list) {
            List<Object> result = new ArrayList<>();
            for (Object item : list) {
                result.add(expandNestedStructure(item));
            }
            return result;
        } else if (data instanceof Map map) {
            Map<String, Object> result = new LinkedHashMap<>();
            for (Object entry : map.entrySet()) {
                Map.Entry<String, Object> e = (Map.Entry<String, Object>) entry;
                PathEntry pathResult = navigatePath(e.getKey(), result, true);
                Object expandedValue = expandNestedStructure(e.getValue());
                if (pathResult.container() instanceof Map m) {
                    m.put(pathResult.key(), expandedValue);
                } else if (pathResult.container() instanceof List<?> list
                        && pathResult.key() instanceof Integer index) {
                    @SuppressWarnings("unchecked")
                    List<Object> writableList = (List<Object>) list;
                    writableList.set(index, expandedValue);
                }
                else {
                    // 其余情况不处理
                }
            }
            return result;
        }
        else {
            // 其余情况不处理
        }
        return data;
    }

    private static int normalizeListIndex(int index, int size) {
        return index < 0 ? size + index : index;
    }

    /**
     * Get value by schema (supports str, list, dict schemas).
     */
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public static Object getBySchema(Object schema, Map<String, Object> data) {
        return getBySchema(schema, data, null, true);
    }

    /**
     * Get value by schema with optional nested path prefix.
     */
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public static Object getBySchema(Object schema, Map<String, Object> inputData, String nestedPath, boolean isRoot) {
        // G.MET.03：入参 inputData 不直接当临时变量反复改写，用局部变量承接。
        Map<String, Object> data = resolveSchemaData(inputData, nestedPath);
        if (schema == null || data == null) {
            throw new IllegalStateException("getBySchema() returned no value");
        }
        Object result = schema;
        if (schema instanceof String strSchema) {
            result = resolveStringSchema(strSchema, data, isRoot);
        } else if (schema instanceof Map<?, ?> mapSchema) {
            result = resolveMapSchema(mapSchema, data);
        } else if (schema instanceof List<?> listSchema) {
            result = resolveListSchema(listSchema, data);
        }
        return result;
    }

    /**
     * 解析嵌套路径前缀，返回真正用于取值的数据 Map。
     *
     * @param inputData  原始数据源
     * @param nestedPath 可选嵌套路径前缀，null 或空串表示不下钻
     * @return 下钻后的数据 Map；未指定前缀时原样返回 {@code inputData}
     */
    @SuppressWarnings("unchecked")
    private static Map<String, Object> resolveSchemaData(Map<String, Object> inputData, String nestedPath) {
        if (nestedPath == null || nestedPath.isEmpty()) {
            return inputData;
        }
        Object nested = getValueByNestedPath(nestedPath, inputData);
        if (nested instanceof Map) {
            return (Map<String, Object>) nested;
        }
        throw new IllegalStateException("getBySchema() nested path is not a map: " + nestedPath);
    }

    /**
     * String schema：非根层的普通字符串按字面值返回，其余按路径取值。
     *
     * @param strSchema schema 字符串
     * @param data      数据源
     * @param isRoot    是否根层调用
     * @return schema 字面值或按路径取到的值
     */
    private static Object resolveStringSchema(String strSchema, Map<String, Object> data, boolean isRoot) {
        String originKey = extractOriginKey(strSchema);
        if (originKey.equals(strSchema) && !isRoot) {
            return strSchema;
        }
        return getValueByNestedPath(originKey, data);
    }

    /**
     * Map schema：逐字段取值，引用型字段递归解析，其余字段原样保留。
     *
     * @param mapSchema 字段名到子 schema 的映射
     * @param data      数据源
     * @return 字段名到取值的映射
     */
    private static Map<String, Object> resolveMapSchema(Map<?, ?> mapSchema, Map<String, Object> data) {
        Map<String, Object> result = new LinkedHashMap<>();
        for (Map.Entry<?, ?> entry : mapSchema.entrySet()) {
            String targetKey = asString(entry.getKey());
            Object targetSchema = entry.getValue();
            if (targetSchema instanceof List || targetSchema instanceof Map
                    || (targetSchema instanceof String && isRefPath((String) targetSchema))) {
                result.put(targetKey, getBySchema(targetSchema, data, null, false));
            } else {
                result.put(targetKey, targetSchema);
            }
        }
        return result;
    }

    /**
     * List schema：逐元素递归解析。
     *
     * @param listSchema 子 schema 列表
     * @param data       数据源
     * @return 解析后的取值列表
     */
    private static List<Object> resolveListSchema(List<?> listSchema, Map<String, Object> data) {
        List<Object> result = new ArrayList<>();
        for (Object item : listSchema) {
            result.add(getBySchema(item, data, null, false));
        }
        return result;
    }

    /**
     * Safely extend a list container to accommodate a target index.
     *
     * @param container   the list to extend
     * @param targetIndex the target index that must be reachable
     * @param isFinalIndex if true, fills the target position with an empty map; otherwise empty list
     * @return true if extension succeeded or was not needed
     */
    public static boolean safeExtendContainer(List<Object> container, int targetIndex, boolean isFinalIndex) {
        if (!canExtendContainer(container, targetIndex)) {
            return false;
        }
        int currentLength = container.size();
        if (targetIndex < currentLength) {
            return true;
        }
        for (int i = currentLength; i < targetIndex; i++) {
            container.add(null);
        }
        container.add(isFinalIndex ? new LinkedHashMap<>() : new ArrayList<>());
        return true;
    }

    /**
     * 判断容器与目标下标是否在允许的扩容范围内。
     *
     * @param container   待扩容的列表，允许为 null
     * @param targetIndex 目标下标
     * @return 容器非 null、下标在 [0,10000] 且需要扩容的长度不超过 10000 时返回 true
     */
    private static boolean canExtendContainer(List<Object> container, int targetIndex) {
        if (container == null || targetIndex < 0 || targetIndex > 10000) {
            return false;
        }
        return targetIndex - container.size() + 1 <= 10000;
    }

    /**
     * Navigate through a nested list structure using a path of indexes.
     * Returns [adjustedIndex, container] or [null, null] on failure.
     *
     * @param indexes       list of integer indexes
     * @param source        the root list
     * @param createIfAbsent if true, extend lists to reach target
     * @return Object array [Integer index, List container]
     */
    @SuppressWarnings("unchecked")
    /**
     * Auto-generated for codecheck compliance.
     */
    public static Object[] rootToIndex(List<Integer> indexes, List<Object> source, boolean createIfAbsent) {
        PathEntry entry = navigateIndex(indexes, source, createIfAbsent);
        return new Object[]{entry.key(), entry.container()};
    }

    /** 内部实现：按 index 路径逐层下行，返回 {@code 下标 + 容器} 的 {@link PathEntry}。 */
    private static PathEntry navigateIndex(List<Integer> indexes, List<Object> source, boolean createIfAbsent) {
        validateIndexTypes(indexes);
        if (source == null || indexes.isEmpty()) {
            return NOT_FOUND;
        }
        if (indexes.size() > 10) {
            throw new IllegalArgumentException("Nesting level too deep, level limit is 10");
        }

        Object current = source;
        for (int i = 0; i < indexes.size() - 1; i++) {
            current = descendIndex(current, indexes.get(i), createIfAbsent);
            if (current == ABSENT) {
                return NOT_FOUND;
            }
        }
        return finishIndex(current, indexes.get(indexes.size() - 1), createIfAbsent);
    }

    /** 校验入参：必须是非空的整数列表。 */
    private static void validateIndexTypes(List<Integer> indexes) {
        if (indexes == null) {
            throw new IllegalArgumentException("indexes must be a list");
        }
        for (Object idx : indexes) {
            if (!(idx instanceof Integer)) {
                throw new IllegalArgumentException("all elements in indexes must be integers");
            }
        }
    }

    /** 负下标转正；越界返回 null，超过上限直接抛错。 */
    private static Integer normalizeIndex(int idx, int size) {
        if (idx < 0) {
            int adjusted = idx + size;
            return adjusted < 0 ? null : adjusted;
        }
        if (idx > 10000) {
            throw new IllegalArgumentException("Index must be between [0,10000]");
        }
        return idx;
    }

    /** 中间层：取下一层容器；缺失且允许创建时扩容补位。 */
    @SuppressWarnings("unchecked")
    private static Object descendIndex(Object current, int idx, boolean createIfAbsent) {
        if (!(current instanceof List)) {
            return ABSENT;
        }
        List<Object> currentList = (List<Object>) current;
        Integer adjustedIdx = normalizeIndex(idx, currentList.size());
        if (adjustedIdx == null || !ensureIndexSlot(currentList, adjustedIdx, createIfAbsent, false)) {
            return ABSENT;
        }
        return checkedListChild(currentList, adjustedIdx);
    }

    /** 最后一层：必要时扩容，返回 {@code 下标 + list} 的 {@link PathEntry}。 */
    @SuppressWarnings("unchecked")
    private static PathEntry finishIndex(Object current, int idx, boolean createIfAbsent) {
        if (!(current instanceof List)) {
            return NOT_FOUND;
        }
        List<Object> finalList = (List<Object>) current;
        Integer adjustedFinalIdx = normalizeIndex(idx, finalList.size());
        if (adjustedFinalIdx == null || !ensureIndexSlot(finalList, adjustedFinalIdx, createIfAbsent, true)) {
            return NOT_FOUND;
        }
        return new PathEntry(adjustedFinalIdx, finalList);
    }

    /**
     * 必要时把列表扩到目标下标可达。
     *
     * @param list           目标列表
     * @param index          目标下标（已归一，非负）
     * @param createIfAbsent 是否允许扩容
     * @param isFinalIndex   是否为最后一层（决定补位元素是 Map 还是 List）
     * @return 下标已可达时返回 true；不允许扩容或扩容失败时返回 false
     */
    private static boolean ensureIndexSlot(List<Object> list, int index, boolean createIfAbsent,
            boolean isFinalIndex) {
        if (index < list.size()) {
            return true;
        }
        return createIfAbsent && safeExtendContainer(list, index, isFinalIndex);
    }

    /**
     * 取中间层的子容器。
     *
     * @param list  当前列表
     * @param index 已确认可达的下标
     * @return 子容器；值为非 null 且不是 List 时返回 {@link #ABSENT}
     */
    private static Object checkedListChild(List<Object> list, int index) {
        Object next = list.get(index);
        if (next != null && !(next instanceof List)) {
            return ABSENT;
        }
        return next;
    }


    /**
     * Sentinel class for representing end frame markers.
     */
    public static final class EndFrame {
        public static final String MESSAGE = "all streaming outputs finish";

        private EndFrame() {
        }
    }

    private static String asString(Object value) {
        if (!(value instanceof String s)) {
            throw new IllegalStateException("asString() returned no value");
        }
        return s;
    }

    private static int toInt(Object value) {
        return value instanceof Number number ? number.intValue() : 0;
    }
}
