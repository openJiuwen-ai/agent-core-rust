//! 迁移自 `SessionUtilsTest.java`（`getBySchema` / `updateDict` /
//! `splitNestedPath` / `isRefPath` / `extractOriginKey`）。
//!
//! 直接使用 `openjiuwen_core::session::utils` 的真实 API。

use serde_json::json;

use openjiuwen_core::session::utils::{extract_origin_key, get_by_schema, is_ref_path, split_nested_path, update_dict};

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
    // Rust `get_by_schema` 在引用不存在时整个返回 `None`（经 `?` 传播），
    // 而非 Java 的"解析为 null"。此处按 Rust 语义断言不 panic 且返回 None。
    let result = get_by_schema(&schema, &data);
    assert!(result.is_none());
}

// ---- splitNestedPath ----

use openjiuwen_core::session::utils::PathSeg;

#[test]
fn split_nested_path_simple_dot_path() {
    assert_eq!(
        split_nested_path("a.b.c"),
        vec![PathSeg::Key("a".into()), PathSeg::Key("b".into()), PathSeg::Key("c".into())]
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