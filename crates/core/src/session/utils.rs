//! SessionUtils — pure data-manipulation helpers ported from
//! `com.openjiuwen.core.session.SessionUtils`.
//!
//! Ported verbatim from the Java logic (nested-path navigation, ref-path
//! extraction, schema-driven projection, container extension). All functions
//! are pure — no shared state, no locks. Thread-safety is the caller's job.
//!
//! Map type note: Java uses `LinkedHashMap` (insertion-ordered) and Python's
//! `dict` is insertion-ordered too. We use `serde_json::Map`, which is
//! `IndexMap`-backed because the workspace builds `serde_json` with the
//! `preserve_order` feature — so JSON object key order is insertion order,
//! matching both upstreams. Order is not semantically meaningful for any
//! consumer here (templates resolve by key; state is a key bag), but parity is
//! free with that feature on.

use std::mem;

use serde_json::{Map, Value};

use crate::common::exception::{validate_error, StatusCode};

/// One segment of a parsed nested path. Java mixes `String` and `Integer` in a
/// `List<Object>`; Rust uses a tagged enum (parsing `Value::String` /
/// `Value::Number` would be lossy and slow).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PathSeg {
    Key(String),
    Index(i64),
}

/// DoS guard — matches Java's 1000-char truncation before applying the
/// ref-pattern scan.
const REF_SCAN_MAX_LENGTH: usize = 1000;
pub const NESTED_PATH_SPLIT: &str = ".";
pub const NESTED_PATH_LIST_SPLIT: &str = "[";

// ————— 确定性文本扫描器（原 ref/index 两个正则退役；语义对齐说明见各函数） —————

/// 数字字符判定：regex `\d`（Unicode Nd）的现实子集——ASCII 数字 + 全角
/// 数字 `０-９`。混排捕获串必然 `parse` 失败被跳过，与旧 `\d` 行为一致。
fn is_digit_char(c: char) -> bool {
    c.is_ascii_digit() || ('０'..='９').contains(&c)
}

/// `pos`（须在字符边界上）的下一个字符边界；用于未命中时按字符推进起点。
fn next_char_boundary(text: &str, pos: usize) -> usize {
    (pos + 1..text.len())
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(text.len())
}

/// 首个 `${...}`（内段不含 `{`/`}`，对齐 `\$\{([^{}]*)\}`）的内部文本。
/// 内段字符类与 `}` 互斥 ⇒ 无回溯等价；失配时从该 `${` 之后继续找
/// （`$` 与 `{` 互斥，不存在被跳过的重叠 `${` 起点）。
fn find_first_ref_inner(key: &str) -> Option<&str> {
    let mut search = 0;
    while let Some(open) = key[search..].find("${") {
        let start = search + open + "${".len();
        let body = &key[start..];
        let len = body
            .find(|c: char| c == '{' || c == '}')
            .unwrap_or(body.len());
        if body[len..].starts_with('}') {
            return Some(&body[..len]);
        }
        search = start;
    }
    None
}

/// `\[(-?\d+)\]|\['([^']*)']` 的非重叠迭代（分支按声明序：先数字索引
/// 后单引号键）。leftmost-first；失配起点前进一个字符。
fn scan_index_segments(part: &str) -> Vec<PathSeg> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < part.len() {
        match try_index_segment(&part[pos..]) {
            Some((len, seg)) => {
                out.push(seg);
                pos += len;
            }
            None => pos = next_char_boundary(part, pos),
        }
    }
    out
}

fn try_index_segment(s: &str) -> Option<(usize, PathSeg)> {
    let after_bracket = s.strip_prefix('[')?;
    // 分支一：\[(-?\d+)\]
    let (sign_len, digits_part) = match after_bracket.strip_prefix('-') {
        Some(rest) => (1, rest),
        None => (0, after_bracket),
    };
    let d = digits_part
        .find(|c: char| !is_digit_char(c))
        .unwrap_or(digits_part.len());
    if d > 0 && digits_part[d..].starts_with(']') {
        // 捕获含符号位：`(-?\d+)` 从 `[` 之后起取「- 与数字串」整体。
        if let Ok(index) = s[1..1 + sign_len + d].parse::<i64>() {
            return Some((1 + sign_len + d + 1, PathSeg::Index(index)));
        }
    }
    // 分支二：\['([^']*)']
    let quoted = after_bracket.strip_prefix('\'')?;
    let q = quoted.find('\'').unwrap_or(quoted.len());
    if quoted[q..].starts_with("']") {
        return Some((1 + 1 + q + 2, PathSeg::Key(quoted[..q].to_string())));
    }
    None
}

/// Java: `path != null && path.length() > 3 && path.startsWith("${") && path.endsWith("}")`.
pub fn is_ref_path(path: &str) -> bool {
    path.len() > 3 && path.starts_with("${") && path.ends_with('}')
}

/// Extract the inner text of the first `${...}` in `key`; passthrough if no
/// `$` is present or no match is found. Truncates to `REF_SCAN_MAX_LENGTH`
/// bytes before scanning to mirror Java's DoS guard.
pub fn extract_origin_key(key: &str) -> String {
    if !key.contains('$') {
        return key.to_string();
    }
    let sub = key.get(..REF_SCAN_MAX_LENGTH).unwrap_or(key);
    if let Some(inner) = find_first_ref_inner(sub) {
        return inner.to_string();
    }
    key.to_string()
}

/// Parse `"a.b.c[1].d"` / `"a.b.c['key'].d"` into a sequence of segments.
/// Returns empty for keys with no `.`/`[`/`['`.
pub fn split_nested_path(nested_key: &str) -> Vec<PathSeg> {
    if !nested_key.contains('.') && !nested_key.contains('[') {
        // Java also checks `['` separately; `['` implies `[` so the combined
        // `[` check is sufficient.
        return Vec::new();
    }
    let mut result = Vec::new();
    for part in nested_key.split('.') {
        if part.contains('[') {
            let base_part = part.split('[').next().unwrap_or("");
            if !base_part.is_empty() {
                result.push(PathSeg::Key(base_part.to_string()));
            }
            result.extend(scan_index_segments(part));
        } else {
            // Rust `str::split('.')` keeps trailing empties (matches Java
            // `split("\\.", -1)`), so `"a."` -> `["a", ""]`.
            result.push(PathSeg::Key(part.to_string()));
        }
    }
    result
}

/// Navigate `source` immutably to the **parent container** of `nested_path`
/// and return `(leaf_key, &parent)`. Caller reads `parent[leaf_key]`.
///
/// `create_if_absent` is accepted for API symmetry with [`root_to_path_mut`]
/// but has no effect here — an immutable view cannot create missing slots, so
/// a missing key/index yields `None` regardless. (The only caller,
/// [`get_value_by_nested_path`], passes `false`.)
pub fn root_to_path<'a>(
    nested_path: &str,
    source: &'a Value,
    _create_if_absent: bool,
) -> Option<(PathSeg, &'a Value)> {
    let paths = split_nested_path(nested_path);
    if paths.is_empty() {
        return Some((PathSeg::Key(nested_path.to_string()), source));
    }
    let mut current = source;
    for i in 0..paths.len() {
        let is_last = i == paths.len() - 1;
        match &paths[i] {
            PathSeg::Key(k) => {
                if !current.is_object() {
                    return None; // Java: current must be a Map, else [null,null]
                }
                let obj = current.as_object().unwrap();
                if !obj.contains_key(k) {
                    return None;
                }
                if is_last {
                    return Some((PathSeg::Key(k.clone()), current));
                }
                let next = current.get(k).unwrap();
                if next.is_null() {
                    // Java: `!createIfAbsent AND next == null` -> [null,null].
                    // Immutable variant never creates, so a null intermediate
                    // is always a dead end.
                    return None;
                }
                current = next;
            }
            PathSeg::Index(idx) => {
                if !current.is_array() {
                    return None;
                }
                let idx = *idx;
                if is_last {
                    // Java returns [intPath, current] for isLast (caller wraps
                    // negatives); no padding on the immutable path.
                    return Some((PathSeg::Index(idx), current));
                }
                if idx < 0 {
                    // Java: `list.get(negative)` throws IndexOutOfBounds
                    // (uncaught in rootToPath). Rust returns None.
                    return None;
                }
                let idx_u = idx as usize;
                let arr = current.as_array().unwrap();
                if idx_u >= arr.len() {
                    return None;
                }
                let next = &arr[idx_u];
                if next.is_null() {
                    return None;
                }
                current = next;
            }
        }
    }
    None
}

/// Navigate `source` mutably to the **parent container** of `nested_path`,
/// creating intermediate containers when `create_if_absent` is true. Returns
/// `(leaf_key, &mut parent)`; caller mutates `parent[leaf_key]`.
pub fn root_to_path_mut<'a>(
    nested_path: &str,
    source: &'a mut Value,
    create_if_absent: bool,
) -> Option<(PathSeg, &'a mut Value)> {
    let paths = split_nested_path(nested_path);
    if paths.is_empty() {
        return Some((PathSeg::Key(nested_path.to_string()), source));
    }
    let mut current = source;
    for i in 0..paths.len() {
        let is_last = i == paths.len() - 1;
        match &paths[i] {
            PathSeg::Key(k) => {
                if !current.is_object() {
                    // Java: non-Map current -> [null,null]. No auto-create.
                    return None;
                }
                let obj = current.as_object_mut().unwrap();
                if !obj.contains_key(k) {
                    if !create_if_absent {
                        return None;
                    }
                    // Peek next segment: if Index, create an Array; else Object.
                    let next_is_index =
                        i + 1 < paths.len() && matches!(paths[i + 1], PathSeg::Index(_));
                    if !is_last && next_is_index {
                        obj.insert(k.clone(), Value::Array(Vec::new()));
                    } else {
                        obj.insert(k.clone(), Value::Object(Map::new()));
                    }
                }
                if is_last {
                    return Some((PathSeg::Key(k.clone()), current));
                }
                let next_null = current.get(k).map_or(true, |v| v.is_null());
                if !create_if_absent && next_null {
                    return None;
                }
                current = current.get_mut(k).unwrap();
            }
            PathSeg::Index(idx) => {
                if !current.is_array() {
                    return None; // Java: non-List current -> [null,null]
                }
                let idx = *idx;
                // Pad for positive out-of-range (Java: `while size <= idx: add(null)`).
                if idx >= 0 {
                    let idx_u = idx as usize;
                    let arr = current.as_array_mut().unwrap();
                    if idx_u >= arr.len() {
                        if !create_if_absent {
                            return None;
                        }
                        while arr.len() <= idx_u {
                            arr.push(Value::Null);
                        }
                    }
                }
                if is_last {
                    // Return the index (negatives handled by caller via wrap).
                    return Some((PathSeg::Index(idx), current));
                }
                if idx < 0 {
                    // Java: `list.get(negative)` throws; Rust returns None.
                    return None;
                }
                let idx_u = idx as usize;
                let next_null = current.get(idx_u).map_or(true, |v| v.is_null());
                if !create_if_absent && next_null {
                    return None;
                }
                current = current.get_mut(idx_u).unwrap();
            }
        }
    }
    None
}

/// Read `source[nested_key]`, supporting negative-index wrap. Returns `None`
/// for missing paths or type mismatches (Java swallows the
/// `ClassCastException` in a catch-all).
pub fn get_value_by_nested_path(nested_key: &str, source: &Value) -> Option<Value> {
    let (key, container) = root_to_path(nested_key, source, false)?;
    match (container, &key) {
        (Value::Array(arr), PathSeg::Index(i)) => {
            let idx = if *i < 0 { arr.len() as i64 + *i } else { *i };
            if idx >= 0 && (idx as usize) < arr.len() {
                arr.get(idx as usize).cloned()
            } else {
                None
            }
        }
        (Value::Object(obj), PathSeg::Key(k)) => obj.get(k).cloned(),
        _ => None, // String key on List / Integer key on Map -> None (ClassCastException-equiv)
    }
}

/// `index < 0 ? size + index : index` (Java `normalizeListIndex`).
fn normalize_list_index(index: i64, size: i64) -> i64 {
    if index < 0 {
        size + index
    } else {
        index
    }
}

/// Merge `update` into `source`. A `null` value means delete (unless
/// `ignore_delete`); maps merge recursively. Two-pass: deletes are deferred so
/// the borrow checker is satisfied and so an early delete cannot be undone by
/// a later put at the same path — deletes always win (applied last).
pub fn update_dict(update: &Map<String, Value>, source: &mut Value, ignore_delete: bool) {
    // Snapshot the update entries: we cannot hold a `&mut Value` from
    // `root_to_path_mut` across the next iteration's re-borrow of `source`.
    let ops: Vec<(String, Option<Value>)> = update
        .iter()
        .map(|(k, v)| (k.clone(), if v.is_null() { None } else { Some(v.clone()) }))
        .collect();
    let mut deletes: Vec<String> = Vec::new();
    for (k, v) in &ops {
        let is_delete = v.is_none() && !ignore_delete;
        if is_delete {
            deletes.push(k.clone());
        } else {
            // `ignore_delete=true` + null -> Java calls `updateByKey(k, null, …)`
            // which sets the slot to Null (not deleted). `unwrap_or(Null)`
            // preserves that.
            let val = v.clone().unwrap_or(Value::Null);
            if let Some((key, container)) = root_to_path_mut(k, source, true) {
                update_by_key(&key, &val, container);
            }
        }
    }
    if !ignore_delete {
        for k in &deletes {
            // Re-resolve with create_if_absent=false (don't create-then-delete).
            if let Some((key, container)) = root_to_path_mut(k, source, false) {
                delete_by_key(&key, container);
            }
        }
    }
}

/// Set `source[key] = new_value`, recursively merging when both the existing
/// slot and the new value are Objects. The recursive merge uses the
/// take/merge/put pattern to satisfy the borrow checker (Java mutates the
/// child in place via a direct `&mut`).
pub fn update_by_key(key: &PathSeg, new_value: &Value, source: &mut Value) {
    let expanded = expand_nested_structure(new_value);
    match source {
        Value::Object(map) => {
            if let PathSeg::Key(k) = key {
                let existing_is_obj = matches!(map.get(k), Some(Value::Object(_)));
                if existing_is_obj && expanded.is_object() {
                    // Recursive merge: take child, merge into it, put back.
                    let mut child_val = mem::take(map.get_mut(k).unwrap());
                    let upd: Map<String, Value> = expanded.as_object().unwrap().clone();
                    update_dict(&upd, &mut child_val, false);
                    map.insert(k.clone(), child_val);
                } else {
                    map.insert(k.clone(), expanded);
                }
            }
        }
        Value::Array(arr) => {
            if let PathSeg::Index(i) = key {
                let idx = normalize_list_index(*i, arr.len() as i64);
                if idx < 0 || idx as usize >= arr.len() {
                    return;
                }
                let idx_u = idx as usize;
                let existing_is_obj = matches!(arr.get(idx_u), Some(Value::Object(_)));
                if existing_is_obj && expanded.is_object() {
                    let mut child_val = mem::take(&mut arr[idx_u]);
                    let upd: Map<String, Value> = expanded.as_object().unwrap().clone();
                    update_dict(&upd, &mut child_val, false);
                    arr[idx_u] = child_val;
                } else {
                    arr[idx_u] = expanded;
                }
            }
        }
        _ => {}
    }
}

/// Remove `source[key]`. For a Map this deletes the entry; for a List it
/// **sets the slot to null** (length preserved) — do NOT use `Vec::remove`
/// (it shifts elements and changes indexes).
pub fn delete_by_key(key: &PathSeg, source: &mut Value) {
    match source {
        Value::Object(map) => {
            if let PathSeg::Key(k) = key {
                map.remove(k);
            }
        }
        Value::Array(arr) => {
            if let PathSeg::Index(i) = key {
                if *i >= 0 {
                    let idx_u = *i as usize;
                    if idx_u < arr.len() {
                        arr[idx_u] = Value::Null;
                    }
                }
            }
        }
        _ => {}
    }
}

/// "Expand" a map whose keys contain dotted/bracketed path strings into a
/// proper nested structure: `{"a.b": 1, "c[0]": 2}` -> `{"a":{"b":1},"c":[2]}`.
/// Recurses on values so nested maps/lists are also expanded. Scalars pass
/// through unchanged.
pub fn expand_nested_structure(data: &Value) -> Value {
    match data {
        Value::Array(arr) => Value::Array(arr.iter().map(expand_nested_structure).collect()),
        Value::Object(obj) => {
            // Snapshot (key, expanded-value) pairs so we can mutably borrow
            // `result` via `root_to_path_mut` without aliasing `obj`.
            let entries: Vec<(String, Value)> = obj
                .iter()
                .map(|(k, v)| (k.clone(), expand_nested_structure(v)))
                .collect();
            let mut result: Value = Value::Object(Map::new());
            for (k, expanded_value) in entries {
                if let Some((path_key, container)) = root_to_path_mut(&k, &mut result, true) {
                    match (&path_key, container) {
                        (PathSeg::Key(pk), Value::Object(m)) => {
                            m.insert(pk.clone(), expanded_value);
                        }
                        (PathSeg::Index(idx), Value::Array(a)) => {
                            // `root_to_path_mut(create=true)` already padded the
                            // list to reach `idx`, so this set is in-bounds.
                            if *idx >= 0 && (*idx as usize) < a.len() {
                                a[*idx as usize] = expanded_value;
                            }
                        }
                        _ => {}
                    }
                }
            }
            result
        }
        _ => data.clone(),
    }
}

/// 1-arg overload — delegates to [`get_by_schema_full`] with no nested-path
/// pre-resolution and `is_root=true`.
pub fn get_by_schema(schema: &Value, data: &Value) -> Option<Value> {
    get_by_schema_full(schema, data, None, true)
}

/// Project `data` according to `schema`:
/// - **String schema at root**: always resolved as a path (even a bare
///   `"a.b"` is treated as `data["a"]["b"]`).
/// - **String schema non-root**: `${ref}` -> resolve; plain string -> literal.
/// - **Map schema**: each entry is a sub-schema; non-ref scalars pass through
///   as literals, Lists/Maps/ref-strings recurse with `is_root=false`.
/// - **List schema**: every item is a sub-schema, recursed with `is_root=false`.
/// - **nested_path**: if given and non-empty, first resolve `data[nested_path]`
///   to a sub-Map and project against that.
pub fn get_by_schema_full(
    schema: &Value,
    data: &Value,
    nested_path: Option<&str>,
    is_root: bool,
) -> Option<Value> {
    let owned_nested;
    let data_ref: &Value = if let Some(np) = nested_path.filter(|s| !s.is_empty()) {
        owned_nested = get_value_by_nested_path(np, data)?;
        if !owned_nested.is_object() {
            return None;
        }
        &owned_nested
    } else {
        data
    };

    if schema.is_null() || data_ref.is_null() {
        return None;
    }

    match schema {
        Value::String(str_schema) => {
            let origin_key = extract_origin_key(str_schema);
            if origin_key.as_str() == str_schema.as_str() && !is_root {
                // Not a ref AND not root -> literal passthrough.
                return Some(schema.clone());
            }
            get_value_by_nested_path(&origin_key, data_ref)
        }
        Value::Object(map_schema) => {
            let mut result = Map::new();
            for (target_key, target_schema) in map_schema {
                let recurse = match target_schema {
                    Value::Array(_) | Value::Object(_) => true,
                    Value::String(s) => is_ref_path(s),
                    _ => false,
                };
                if recurse {
                    // Python assigns the recursive result verbatim
                    // (`utils.py:99`) — an unresolvable ref yields `None` for
                    // THAT key only and never aborts the sibling keys. (Was a
                    // `?`, which nulled the whole projection; `test_end.py:28`
                    // `{"query": "${a}", "response_node": "${response_mode}"}`
                    // against `{"a": 1, "b": "haha"}` is the case that caught
                    // it.)
                    let v = get_by_schema_full(target_schema, data_ref, None, false)
                        .unwrap_or(Value::Null);
                    result.insert(target_key.clone(), v);
                } else {
                    // Literal (scalar, plain string, null).
                    result.insert(target_key.clone(), target_schema.clone());
                }
            }
            Some(Value::Object(result))
        }
        Value::Array(list_schema) => {
            let mut result = Vec::with_capacity(list_schema.len());
            for item in list_schema {
                // Python `result.append(get_by_schema(item, data, is_root=
                // False))` (utils.py:106) — a `None` item is appended, not
                // propagated.
                result.push(get_by_schema_full(item, data_ref, None, false).unwrap_or(Value::Null));
            }
            Some(Value::Array(result))
        }
        _ => Some(schema.clone()), // scalars at root
    }
}

/// Safely extend a list so that index `target_index` is reachable. Pads
/// `Null`s before the target, then inserts an empty Map (if `is_final_index`)
/// or Array at the target slot. Caps target and expansion at 10000.
pub fn safe_extend_container(
    container: &mut Vec<Value>,
    target_index: i64,
    is_final_index: bool,
) -> bool {
    if target_index < 0 || target_index > 10000 {
        return false;
    }
    let target = target_index as usize;
    let current_length = container.len();
    if target < current_length {
        return true;
    }
    let expansion_needed = target - current_length + 1;
    if expansion_needed > 10000 {
        return false;
    }
    for _ in current_length..target {
        container.push(Value::Null);
    }
    container.push(if is_final_index {
        Value::Object(Map::new())
    } else {
        Value::Array(Vec::new())
    });
    true
}

/// Navigate a list-of-lists using a path of integer indexes, returning the
/// final `(index, &mut Vec)`. Depth is capped at 10; indexes at `[0, 10000]`.
/// Negative indexes wrap once (`size + idx`); if still negative -> `None`.
pub fn root_to_index_mut<'a>(
    indexes: &[i64],
    source: Option<&'a mut Value>,
    create_if_absent: bool,
) -> Result<Option<(i64, &'a mut Vec<Value>)>, crate::common::exception::BaseError> {
    if indexes.is_empty() {
        return Ok(None);
    }
    if indexes.len() > 10 {
        return Err(validate_error(
            StatusCode::InteractionInputInvalid,
            "Nesting level too deep, level limit is 10",
        ));
    }
    let mut current = match source {
        Some(v) => v,
        None => return Ok(None),
    };

    // Intermediate indexes (all but last).
    if indexes.len() > 1 {
        for &idx in &indexes[..indexes.len() - 1] {
            if !current.is_array() {
                return Ok(None);
            }
            let arr = current.as_array_mut().unwrap();
            let adjusted = if idx < 0 {
                let a = idx + arr.len() as i64;
                if a < 0 {
                    return Ok(None);
                }
                a
            } else {
                if idx > 10000 {
                    return Err(validate_error(
                        StatusCode::InteractionInputInvalid,
                        "Index must be between [0,10000]",
                    ));
                }
                idx
            };
            let adjusted_u = adjusted as usize;
            if adjusted_u >= arr.len() {
                if !create_if_absent {
                    return Ok(None);
                }
                if !safe_extend_container(arr, adjusted, false) {
                    return Ok(None);
                }
            }
            current = arr.get_mut(adjusted_u).unwrap();
            if !current.is_null() && !current.is_array() {
                return Ok(None);
            }
        }
    }

    // Final index.
    if !current.is_array() {
        return Ok(None);
    }
    let final_list = current.as_array_mut().unwrap();
    let final_idx = *indexes.last().unwrap();
    let adjusted_final = if final_idx < 0 {
        let a = final_idx + final_list.len() as i64;
        if a < 0 {
            return Ok(None);
        }
        a
    } else {
        if final_idx > 10000 {
            return Err(validate_error(
                StatusCode::InteractionInputInvalid,
                "Index must be between [0,10000]",
            ));
        }
        final_idx
    };
    let adjusted_final_u = adjusted_final as usize;
    if adjusted_final_u >= final_list.len() {
        if !create_if_absent {
            return Ok(None);
        }
        if !safe_extend_container(final_list, adjusted_final, true) {
            return Ok(None);
        }
    }
    Ok(Some((adjusted_final, final_list)))
}

/// Sentinel marking the end of a streaming output sequence.
/// Java: `SessionUtils.EndFrame` with `MESSAGE = "all streaming outputs finish"`.
pub struct EndFrame;
impl EndFrame {
    pub const MESSAGE: &'static str = "all streaming outputs finish";
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn is_ref_path_edges() {
        assert!(is_ref_path("${x}"));
        assert!(is_ref_path("${a.b.c}"));
        assert!(!is_ref_path("${}")); // len 3
        assert!(!is_ref_path("literal"));
        assert!(!is_ref_path(""));
        assert!(!is_ref_path("${x")); // no closing brace
    }

    #[test]
    fn extract_origin_key_basic() {
        assert_eq!(extract_origin_key("${a.b}"), "a.b");
        assert_eq!(extract_origin_key("literal"), "literal");
        assert_eq!(extract_origin_key("${a}${b}"), "a"); // first match
        assert_eq!(extract_origin_key("no_dollar_here"), "no_dollar_here");
        assert_eq!(extract_origin_key("prefix${inner}suffix"), "inner");
    }

    #[test]
    fn extract_origin_key_truncation() {
        // 2000-char string of 'a' with a ${x} near the end beyond 1000 bytes.
        let mut key = String::new();
        for _ in 0..2000 {
            key.push('a');
        }
        key.push_str("${x}");
        // ${x} is beyond byte 1000 -> not found in truncated substring -> passthrough.
        assert_eq!(extract_origin_key(&key), key);
    }

    #[test]
    fn split_nested_path_variants() {
        assert_eq!(
            split_nested_path("a.b.c"),
            vec![
                PathSeg::Key("a".into()),
                PathSeg::Key("b".into()),
                PathSeg::Key("c".into())
            ]
        );
        assert_eq!(
            split_nested_path("a.b.c[1].d"),
            vec![
                PathSeg::Key("a".into()),
                PathSeg::Key("b".into()),
                PathSeg::Key("c".into()),
                PathSeg::Index(1),
                PathSeg::Key("d".into()),
            ]
        );
        assert_eq!(
            split_nested_path("a.b.c['key'].d"),
            vec![
                PathSeg::Key("a".into()),
                PathSeg::Key("b".into()),
                PathSeg::Key("c".into()),
                PathSeg::Key("key".into()),
                PathSeg::Key("d".into()),
            ]
        );
        assert_eq!(split_nested_path("[1]"), vec![PathSeg::Index(1)]);
        assert_eq!(
            split_nested_path("c[1][2]"),
            vec![
                PathSeg::Key("c".into()),
                PathSeg::Index(1),
                PathSeg::Index(2)
            ]
        );
        // Java quirk: empty middle/trailing segments preserved.
        assert_eq!(
            split_nested_path("a..b"),
            vec![
                PathSeg::Key("a".into()),
                PathSeg::Key("".into()),
                PathSeg::Key("b".into())
            ]
        );
        assert_eq!(
            split_nested_path("a."),
            vec![PathSeg::Key("a".into()), PathSeg::Key("".into())]
        );
        assert!(split_nested_path("").is_empty());
        assert!(split_nested_path("abc").is_empty());
    }

    #[test]
    fn get_value_by_nested_path_map_and_list() {
        let data = json!({"a": {"b": {"c": 42}}, "arr": [10, 20, 30]});
        assert_eq!(get_value_by_nested_path("a.b.c", &data), Some(json!(42)));
        assert_eq!(get_value_by_nested_path("arr[1]", &data), Some(json!(20)));
        assert_eq!(get_value_by_nested_path("arr[-1]", &data), Some(json!(30))); // negative wrap
        assert_eq!(get_value_by_nested_path("a.missing", &data), None);
        assert_eq!(get_value_by_nested_path("a.b.c.deep", &data), None); // descend into scalar
    }

    #[test]
    fn get_value_by_nested_path_top_level_key() {
        let data = json!({"x": 1});
        // No separators -> root_to_path returns (Key("x"), source); then obj.get("x").
        assert_eq!(get_value_by_nested_path("x", &data), Some(json!(1)));
        assert_eq!(get_value_by_nested_path("missing", &data), None);
    }

    #[test]
    fn update_dict_simple_set_and_create() {
        let mut src = json!({"a": 1});
        let upd = serde_json::from_value(json!({"b": 2, "c.d": 3})).unwrap();
        update_dict(&upd, &mut src, false);
        assert_eq!(src, json!({"a": 1, "b": 2, "c": {"d": 3}}));
    }

    #[test]
    fn update_dict_null_deletes() {
        let mut src = json!({"a": 1, "b": 2});
        let upd = serde_json::from_value(json!({"a": null})).unwrap();
        update_dict(&upd, &mut src, false);
        assert_eq!(src, json!({"b": 2}));
    }

    #[test]
    fn update_dict_ignore_delete_keeps_null() {
        let mut src = json!({"a": 1});
        let upd = serde_json::from_value(json!({"a": null})).unwrap();
        update_dict(&upd, &mut src, true);
        // ignore_delete=true + null -> slot set to Null (not removed).
        assert_eq!(src, json!({"a": null}));
    }

    #[test]
    fn update_dict_recursive_merge() {
        let mut src = json!({"a": {"x": 1, "y": 2}});
        let upd = serde_json::from_value(json!({"a": {"y": 20, "z": 30}})).unwrap();
        update_dict(&upd, &mut src, false);
        assert_eq!(src, json!({"a": {"x": 1, "y": 20, "z": 30}}));
    }

    #[test]
    fn update_dict_delete_wins_over_put_same_path() {
        // delete of `a` is deferred to the end, so the put of `a.x` is undone.
        let mut src = json!({});
        let upd = serde_json::from_value(json!({"a.x": 2, "a": null})).unwrap();
        update_dict(&upd, &mut src, false);
        assert_eq!(src, json!({}));
    }

    #[test]
    fn delete_by_key_map_vs_list() {
        let mut src = json!({"a": 1, "b": 2});
        delete_by_key(&PathSeg::Key("a".into()), &mut src);
        assert_eq!(src, json!({"b": 2}));

        let mut src = json!([1, 2, 3]);
        delete_by_key(&PathSeg::Index(1), &mut src);
        assert_eq!(src, json!([1, null, 3])); // null, not removed
    }

    #[test]
    fn expand_nested_structure_flattens_path_keys() {
        let data = json!({"a.b": 1, "c[0]": 2, "d": 3});
        let expanded = expand_nested_structure(&data);
        assert_eq!(expanded, json!({"a": {"b": 1}, "c": [2], "d": 3}));
    }

    #[test]
    fn expand_nested_structure_recurses_on_values() {
        let data = json!({"outer.inner": {"k.l": 1}});
        let expanded = expand_nested_structure(&data);
        assert_eq!(expanded, json!({"outer": {"inner": {"k": {"l": 1}}}}));
    }

    #[test]
    fn expand_nested_structure_scalars_passthrough() {
        assert_eq!(expand_nested_structure(&json!(42)), json!(42));
        assert_eq!(expand_nested_structure(&json!("hi")), json!("hi"));
        assert_eq!(expand_nested_structure(&json!([1, 2, 3])), json!([1, 2, 3]));
    }

    #[test]
    fn get_by_schema_root_string_is_path() {
        let data = json!({"a": {"b": 5}});
        // Bare string at root is treated as a path, not a literal.
        assert_eq!(get_by_schema(&json!("a.b"), &data), Some(json!(5)));
    }

    #[test]
    fn get_by_schema_ref_vs_literal_in_map() {
        let data = json!({"user": {"age": 30}, "name": "abc"});
        let schema = json!({"age": "${user.age}", "name": "abc", "const": 99});
        let result = get_by_schema(&schema, &data).unwrap();
        assert_eq!(result["age"], json!(30));
        assert_eq!(result["name"], json!("abc")); // literal passthrough
        assert_eq!(result["const"], json!(99)); // scalar literal
    }

    #[test]
    fn get_by_schema_list_schema_recurses() {
        let data = json!({"a": 1, "b": 2});
        let schema = json!(["${a}", "${b}", "literal"]);
        let result = get_by_schema(&schema, &data).unwrap();
        assert_eq!(result, json!([1, 2, "literal"]));
    }

    #[test]
    fn get_by_schema_nested_map_schema() {
        let data = json!({"u": {"name": "X", "age": 20}});
        let schema = json!({"user": {"name": "${u.name}", "age": "${u.age}"}});
        let result = get_by_schema(&schema, &data).unwrap();
        assert_eq!(result, json!({"user": {"name": "X", "age": 20}}));
    }

    #[test]
    fn safe_extend_container_within_bounds() {
        let mut c = vec![json!(1)];
        // target 0 < len 1 -> already big enough.
        assert!(safe_extend_container(&mut c, 0, true));
        assert_eq!(c, vec![json!(1)]);
        // extend to index 2 (final -> Map at target).
        assert!(safe_extend_container(&mut c, 2, true));
        assert_eq!(c.len(), 3);
        assert_eq!(c[1], json!(null)); // padded
        assert_eq!(c[2], json!({})); // final -> empty Map
    }

    #[test]
    fn safe_extend_container_caps() {
        let mut c: Vec<Value> = vec![];
        assert!(!safe_extend_container(&mut c, -1, true)); // negative
        assert!(!safe_extend_container(&mut c, 10001, true)); // > 10000
                                                              // expansion of 10001 from empty -> rejected.
        assert!(!safe_extend_container(&mut c, 10000, false)); // expansion_needed = 10001
    }

    #[test]
    fn root_to_index_mut_simple() {
        let mut src = json!([[1, 2], [3, 4]]);
        let (idx, list) = root_to_index_mut(&[1, 1], Some(&mut src), false)
            .unwrap()
            .unwrap();
        assert_eq!(idx, 1);
        assert_eq!(*list, vec![json!(3), json!(4)]);
    }

    #[test]
    fn root_to_index_mut_creates_final_map() {
        let mut src = json!([]);
        let (_idx, list) = root_to_index_mut(&[0], Some(&mut src), true)
            .unwrap()
            .unwrap();
        // safe_extend_container(is_final=true) pushed an empty Map at index 0.
        assert_eq!(list[0], json!({}));
    }

    #[test]
    fn root_to_index_mut_too_deep() {
        let mut src = json!([]);
        let idxs: Vec<i64> = (0..11).collect();
        let err = root_to_index_mut(&idxs, Some(&mut src), true).unwrap_err();
        assert!(format!("{err}").contains("Nesting level too deep"));
    }

    #[test]
    fn root_to_index_mut_index_over_cap() {
        let mut src = json!([[]]);
        let err = root_to_index_mut(&[10001], Some(&mut src), true).unwrap_err();
        assert!(format!("{err}").contains("Index must be between"));
    }

    #[test]
    fn end_frame_message() {
        assert_eq!(EndFrame::MESSAGE, "all streaming outputs finish");
    }

    // —— 确定性扫描器替换原正则后的边界钉子（先在旧 regex 实现上验证过语义）——

    #[test]
    fn find_first_ref_skips_nested_brace_open() {
        // `${a${b}`：首个 `${` 后遇 `{`（不在捕获类内）失配，起点推进；
        // 第 2 个 `${` 处命中 → 返回 "b"。
        assert_eq!(extract_origin_key("${a${b}"), "b");
    }

    #[test]
    fn split_nested_path_empty_quoted_key_and_broken_bracket() {
        // `['']` 的空捕获仍是合法 Key；`[12x]` 数字后非 `]`，整段无产出。
        assert_eq!(
            split_nested_path("a['']"),
            vec![PathSeg::Key("a".to_string()), PathSeg::Key("".to_string())]
        );
        assert_eq!(
            split_nested_path("a[12x]"),
            vec![PathSeg::Key("a".to_string())]
        );
    }
}

// —— migrate_tests：原 src/tests/rust/tests/migrate/session/utils.rs 整体挪入
// （session 子模块收 pub(crate)，外部测试挪入 crate 内部；迁移自 Java SessionUtils 相关）——
#[cfg(test)]
mod migrate_tests {
    use super::*;

    use serde_json::json;

    use super::{extract_origin_key, get_by_schema, is_ref_path, split_nested_path, update_dict};

    // ---- updateDict ----

    #[test]
    fn update_dict_create_nested() {
        let mut src = json!({});
        let upd = serde_json::from_value(json!({"a.b": 1})).unwrap();
        update_dict(&upd, &mut src, false);
        assert_eq!(src, json!({"a": {"b": 1}}));
    }

    #[test]
    fn update_dict_add_property() {
        let mut src = json!({"a": 1});
        let upd = serde_json::from_value(json!({"b": 2})).unwrap();
        update_dict(&upd, &mut src, false);
        assert_eq!(src, json!({"a": 1, "b": 2}));
    }

    #[test]
    fn update_dict_merge_map() {
        let mut src = json!({"a": {"x": 1, "y": 2}});
        let upd = serde_json::from_value(json!({"a": {"y": 20, "z": 30}})).unwrap();
        update_dict(&upd, &mut src, false);
        assert_eq!(src, json!({"a": {"x": 1, "y": 20, "z": 30}}));
    }

    #[test]
    fn update_dict_override_with_list() {
        let mut src = json!({"a": {"x": 1}});
        let upd = serde_json::from_value(json!({"a": [1, 2]})).unwrap();
        update_dict(&upd, &mut src, false);
        assert_eq!(src, json!({"a": [1, 2]}));
    }

    #[test]
    fn update_dict_ignore_delete_flag() {
        let mut src = json!({"a": 1});
        let upd = serde_json::from_value(json!({"a": null})).unwrap();
        // ignore_delete=true keeps the slot as null (not removed).
        update_dict(&upd, &mut src, true);
        assert_eq!(src, json!({"a": null}));
    }

    #[test]
    fn null_removes_top_level() {
        let mut src = json!({"a": 1, "b": 2});
        let upd = serde_json::from_value(json!({"a": null})).unwrap();
        update_dict(&upd, &mut src, false);
        assert_eq!(src, json!({"b": 2}));
    }

    #[test]
    fn nested_null_removes() {
        let mut src = json!({"a": {"b": 1, "c": 2}});
        let upd = serde_json::from_value(json!({"a.b": null})).unwrap();
        update_dict(&upd, &mut src, false);
        assert_eq!(src, json!({"a": {"c": 2}}));
    }

    // ---- getBySchema ----

    #[test]
    fn get_by_schema_string() {
        let data = json!({"a": {"b": 5}});
        assert_eq!(get_by_schema(&json!("a.b"), &data), Some(json!(5)));
    }

    #[test]
    fn get_by_schema_plain_map() {
        let data = json!({"x": 1});
        let schema = json!({"x": "${x}"});
        let result = get_by_schema(&schema, &data).unwrap();
        assert_eq!(result, json!({"x": 1}));
    }

    #[test]
    fn get_by_schema_ref_resolution() {
        let data = json!({"user": {"age": 30}});
        let schema = json!({"age": "${user.age}"});
        let result = get_by_schema(&schema, &data).unwrap();
        assert_eq!(result, json!({"age": 30}));
    }

    #[test]
    fn get_by_schema_list_mixed() {
        let data = json!({"a": 1, "b": 2});
        let schema = json!(["${a}", "${b}", "literal"]);
        let result = get_by_schema(&schema, &data).unwrap();
        assert_eq!(result, json!([1, 2, "literal"]));
    }

    #[test]
    fn get_by_schema_nested_map_ref() {
        let data = json!({"u": {"name": "X", "age": 20}});
        let schema = json!({"user": {"name": "${u.name}", "age": "${u.age}"}});
        let result = get_by_schema(&schema, &data).unwrap();
        assert_eq!(result, json!({"user": {"name": "X", "age": 20}}));
    }

    #[test]
    fn get_by_schema_non_existent_ref() {
        let data = json!({"a": 1});
        let schema = json!({"missing": "${nope}"});
        // Python `utils.py:99` is an unconditional assignment: an unresolvable
        // ref resolves to `None` for that key, and the siblings survive. (The
        // migration-era `?`-propagation asserted here made the whole projection
        // `None`; corrected against `test_end.py:28`.)
        let result = get_by_schema(&schema, &data);
        assert_eq!(result, Some(json!({"missing": null})));
    }

    // ---- splitNestedPath ----

    use super::PathSeg;

    #[test]
    fn split_nested_path_simple_dot_path() {
        assert_eq!(
            split_nested_path("a.b.c"),
            vec![
                PathSeg::Key("a".into()),
                PathSeg::Key("b".into()),
                PathSeg::Key("c".into())
            ]
        );
    }

    #[test]
    fn split_nested_path_array_index() {
        assert_eq!(
            split_nested_path("a.b.c[1].d"),
            vec![
                PathSeg::Key("a".into()),
                PathSeg::Key("b".into()),
                PathSeg::Key("c".into()),
                PathSeg::Index(1),
                PathSeg::Key("d".into()),
            ]
        );
    }

    #[test]
    fn split_nested_path_simple_key_no_dots() {
        assert!(split_nested_path("abc").is_empty());
        assert!(split_nested_path("").is_empty());
    }

    #[test]
    fn split_nested_path_negative_index() {
        assert_eq!(
            split_nested_path("a[-1]"),
            vec![PathSeg::Key("a".into()), PathSeg::Index(-1)]
        );
    }

    // ---- isRefPath / extractOriginKey ----

    #[test]
    fn is_ref_path_basic() {
        assert!(is_ref_path("${x}"));
        assert!(is_ref_path("${a.b.c}"));
        assert!(!is_ref_path("literal"));
        assert!(!is_ref_path(""));
        assert!(!is_ref_path("${}"));
    }

    #[test]
    fn extract_origin_key_basic() {
        assert_eq!(extract_origin_key("${a.b}"), "a.b");
        assert_eq!(extract_origin_key("literal"), "literal");
        assert_eq!(extract_origin_key("${a}${b}"), "a");
        assert_eq!(extract_origin_key("prefix${inner}suffix"), "inner");
    }
}
