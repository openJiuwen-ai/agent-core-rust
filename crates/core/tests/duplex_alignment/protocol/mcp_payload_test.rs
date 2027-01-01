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

#[test]
fn request_schema_is_scoped_to_the_current_tool_and_never_revalidates_against_catalog() {
    let card = json!({"properties":{"speed":{"default":3}}});
    let meta = json!({"_input_schema":{"fan":{"required":["zone"],"properties":{"speed":{"default":7}}},"air":{}}});
    assert_eq!(
        McpPayload::prepare_for_tool("fan", &meta, &card, "{}"),
        None
    );
    for (name, speed) in [("fan", 7), ("air", 3), ("other", 3)] {
        let body = McpPayload::prepare_for_tool(name, &meta, &card, r#"{"zone":"left"}"#).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            json!({"zone":"left","speed":speed})
        );
    }
    assert!(McpPayload::request_schema(&json!({"_input_schema":{"fan":false}}), "fan").is_none());
}
