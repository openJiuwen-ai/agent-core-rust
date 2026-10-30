//! Opt-in prompt helpers. The Host supplies rules and verified turn metadata.
//! These functions do not read clocks, select platforms, change bindings or
//! inject prompts into Channel/Core automatically.

/// Append Host-authored stable platform rules to its base system prompt.
///
/// Keep timestamps, sender IDs and other per-turn values out of these inputs
/// to preserve a stable prefix. No built-in platform rules are added.
pub fn build_channel_system_prompt(base_prompt: &str, platform_rules: &str) -> String {
    match (base_prompt.is_empty(), platform_rules.is_empty()) {
        (_, true) => base_prompt.to_owned(),
        (true, false) => platform_rules.to_owned(),
        (false, false) => format!("{base_prompt}\n\n{platform_rules}"),
    }
}

/// Format Host-supplied per-turn metadata as a JSON object in a preamble.
///
/// Field names and values are chosen by the Host (e.g. time, timezone,
/// channel, reply_scope). Values are JSON-escaped, including newlines.
/// Duplicate keys use the last value; empty fields produce no preamble.
/// The Host must supply trusted metadata, exclude credentials and keep
/// authorization/delivery routing in code rather than in this text.
/// Append the original user text after the returned preamble; do not replace
/// the stored original message used for deduplication.
///
/// ```
/// use openjiuwen_gateway::channel::{
///     build_channel_system_prompt, build_channel_turn_context_preamble,
/// };
/// let system = build_channel_system_prompt(
///     "You are a helpful assistant.",
///     "Reply concisely. Reminders use the current authorized conversation.",
/// );
/// let preamble = build_channel_turn_context_preamble(&[
///     ("time", "2026-10-29T14:30:00+08:00"), // supplied by Host's Clock
///     ("timezone", "Asia/Shanghai"),
///     ("channel", "wechat"),
///     ("reply_scope", "current_authorized_conversation"),
/// ]);
/// let query = format!("{preamble}Remind me tomorrow.");
/// // Host uses `system` in its Agent factory and `query` as runtime input.
/// assert!(system.starts_with("You are a helpful assistant."));
/// assert!(query.ends_with("Remind me tomorrow."));
/// assert_eq!(build_channel_turn_context_preamble(&[]), "");
/// ```
pub fn build_channel_turn_context_preamble(fields: &[(&str, &str)]) -> String {
    if fields.is_empty() {
        return String::new();
    }
    let context: serde_json::Map<String, serde_json::Value> = fields
        .iter()
        .map(|(key, value)| {
            (
                (*key).to_owned(),
                serde_json::Value::String((*value).to_owned()),
            )
        })
        .collect();
    format!(
        "[turn-context]\n{}\n[/turn-context]\n\n",
        serde_json::Value::Object(context)
    )
}
