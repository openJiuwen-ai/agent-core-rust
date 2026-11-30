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
        if (nestedKey == null || !(nestedKey instanceof String)) {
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
        for (int i = 0; i < paths.size(); i++) {
            Object path = paths.get(i);
            boolean isLast = (i == paths.size() - 1);
            if (path instanceof String strPath) {
                if (!(current instanceof Map<?, ?> map)) {
                    return NOT_FOUND;
                }
                if (isLast) {
                    return ensureMapLeaf(map, strPath, createIfAbsent);
                }
                Object next = ensureMapChild(map, strPath, createIfAbsent, nextIsInteger(paths, i));
                if (next == ABSENT) {
                    return NOT_FOUND;
                }
                current = next;
            } else if (path instanceof Integer intPath) {
                if (!(current instanceof List<?> list)) {
                    return NOT_FOUND;
                }
                if (isLast) {
                    return ensureListLeaf(list, intPath, createIfAbsent);
                }
                Object next = ensureListChild(list, intPath, createIfAbsent);
                if (next == ABSENT) {
                    return NOT_FOUND;
                }
                current = next;
            }
            else {
                // 其余情况不处理
            }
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
        if (source instanceof Map map) {
            Object existing = map.get(key);
            Object expandedValue = expandNestedStructure(newValue);
            if (existing instanceof Map && expandedValue instanceof Map) {
                updateDict((Map<String, Object>) expandedValue, (Map<String, Object>) existing, false);
            } else {
                map.put(key, expandedValue);
            }
            return;
        }
        if (source instanceof List list && key instanceof Number number) {
            int index = normalizeListIndex(number.intValue(), list.size());
            if (index < 0 || index >= list.size()) {
                return;
            }

            Object existing = list.get(index);
            Object expandedValue = expandNestedStructure(newValue);
            if (existing instanceof Map && expandedValue instanceof Map) {
                updateDict((Map<String, Object>) expandedValue, (Map<String, Object>) existing, false);
            } else {
                list.set(index, expandedValue);
            }
        } else if (source instanceof List<?> list && key instanceof Integer index) {
            @SuppressWarnings("unchecked")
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
    else {
        // 其余情况不处理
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
        Map<String, Object> data = inputData;
        if (nestedPath != null && !nestedPath.isEmpty()) {
            Object nested = getValueByNestedPath(nestedPath, inputData);
            if (nested instanceof Map) {
                @SuppressWarnings("unchecked")
                Map<String, Object> nestedMap = (Map<String, Object>) nested;
                data = nestedMap;
            } else {
                throw new IllegalStateException("getBySchema() nested path is not a map: " + nestedPath);
            }
        }
        if (schema == null || data == null) {
            throw new IllegalStateException("getBySchema() returned no value");
        }
        if (schema instanceof String strSchema) {
            String originKey = extractOriginKey(strSchema);
            if (originKey.equals(strSchema) && !isRoot) {
                return strSchema;
            }
            return getValueByNestedPath(originKey, data);
        } else if (schema instanceof Map<?, ?> mapSchema) {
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
        } else if (schema instanceof List<?> listSchema) {
            List<Object> result = new ArrayList<>();
            for (Object item : listSchema) {
                result.add(getBySchema(item, data, null, false));
            }
            return result;
        }
        else {
            // 其余情况不处理
        }
        return schema;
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
        if (container == null) {
            return false;
        }
        if (targetIndex < 0 || targetIndex > 10000) {
            return false;
        }
        int currentLength = container.size();
        if (targetIndex < currentLength) {
            return true;
        }
        int expansionNeeded = targetIndex - currentLength + 1;
        if (expansionNeeded > 10000) {
            return false;
        }
         {
            for (int i = currentLength; i < targetIndex; i++) {
                container.add(null);
            }
            container.add(isFinalIndex ? new LinkedHashMap<>() : new ArrayList<>());
            return true;
        } 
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
        if (adjustedIdx == null) {
            return ABSENT;
        }
        if (adjustedIdx >= currentList.size()
                && (!createIfAbsent || !safeExtendContainer(currentList, adjustedIdx, false))) {
            return ABSENT;
        }
        Object next = currentList.get(adjustedIdx);
        if (next != null && !(next instanceof List)) {
            return ABSENT;
        }
        return next;
    }

    /** 最后一层：必要时扩容，返回 {@code 下标 + list} 的 {@link PathEntry}。 */
    @SuppressWarnings("unchecked")
    private static PathEntry finishIndex(Object current, int idx, boolean createIfAbsent) {
        if (!(current instanceof List)) {
            return NOT_FOUND;
        }
        List<Object> finalList = (List<Object>) current;
        Integer adjustedFinalIdx = normalizeIndex(idx, finalList.size());
        if (adjustedFinalIdx == null) {
            return NOT_FOUND;
        }
        if (adjustedFinalIdx >= finalList.size()
                && (!createIfAbsent || !safeExtendContainer(finalList, adjustedFinalIdx, true))) {
            return NOT_FOUND;
        }
        return new PathEntry(adjustedFinalIdx, finalList);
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
