use super::*;

#[test]
fn validates_final_arguments_without_losing_numbers_or_nulls() {
    let schema = json!({"$id":"urn:tool:play","type":"object","properties":{"id":{"type":"integer"},"volume":{"default":3}},"required":["id"]});
    assert!(McpPayload::prepare(&schema, "{}").is_none());
    let original = r#"{"id":9007199254740993,"volume":null}"#;
    let prepared = McpPayload::prepare(&schema, original).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&prepared).unwrap(),
        json!({"id":9007199254740993u64,"volume":null})
    );
    assert_eq!(
        serde_json::from_str::<Value>(&McpPayload::prepare(&schema, r#"{"id":1}"#).unwrap())
            .unwrap(),
        json!({"id":1,"volume":3})
    );
    assert!(McpPayload::prepare(
        &json!({"$id":"urn:tool:play","required":["vin"]}),
        &prepared
    )
    .is_none());
}
#[test]
fn structured_single_and_mixed_results() {
    assert_eq!(
        McpResult::parse(&json!({"structuredContent":{},"content":[]})).structured,
        Some(json!({}))
    );
    assert_eq!(
        McpResult::parse(&json!({"content":[{"text":"hello"}]}))
            .single_text
            .as_deref(),
        Some("hello")
    );
    assert!(
        McpResult::parse(&json!({"content":[{"text":"a"},{"text":"b"}]}))
            .single_text
            .is_none()
    );
}
