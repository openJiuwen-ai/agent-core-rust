//! Graph-store helpers — the port of
//! `openjiuwen/core/foundation/store/graph/utils.py` (plan §7.2).
//!
//! The extraction prompts and `graph_memory` share three families of helper:
//! ids ([`get_uuid`]), the store's time representation (a UNIX timestamp plus a
//! timezone offset in units of 15 minutes, [`iso2timestamp`] /
//! [`load_stored_time_from_db`] / [`format_timestamp`]), and turning a
//! conversation into the text an episode is built from
//! ([`format_list_of_messages`]).
//!
//! # Divergences (documented)
//!
//! 1. **`safe_timestamp`'s platform split is not mirrored.** Upstream carries
//!    a branch for the pre-1970 and the negative cases because Windows cannot
//!    represent them natively; `chrono` converts them uniformly, so the port
//!    calls `DateTime::timestamp` and there is no `safe_timestamp` to name.
//!    [`safe_datetime_from_timestamp`] keeps its upstream name but likewise
//!    drops the negative branch — the arithmetic it performed
//!    (`utils.py:145-147`) is what `chrono` already does.
//! 2. **`_store_tz_offset` is not mirrored.** Upstream re-derives the offset by
//!    round-tripping the parsed datetime through its zone *name*
//!    (`utils.py:226-236`, `_store_tz_offset("UTC+08:00") == 32`). The port
//!    reads the offset the parser already has. The two agree for every zone
//!    whose minutes are a multiple of 15 **except** the negative half-hour
//!    ones, where upstream's `int(hr) * 4 + int(mi) // 15` truncates toward
//!    zero (`-05:30` → -18, not -22).
//! 3. **`_load_tz_offset` is [`load_tz_offset`]**, private, and answers UTC
//!    for an out-of-range offset where upstream raises (`utils.py:239-242`).
//!    No in-range caller can reach it: the units come from
//!    [`iso2timestamp`], which reads them off a real zone.
//! 4. **`iso2timestamp` parses the ISO forms the extraction produces**, not
//!    Python `datetime.fromisoformat`'s whole grammar: RFC 3339, the
//!    offset-suffixed forms, the naive `T`/space forms and a bare date. Its
//!    failure log is [`log::error!`] where upstream uses `store_logger`
//!    (`utils.py:206`) — the `[memory]` prefix is the crate's convention.
//! 5. **`format_list_of_messages` substitutes `{key}`, it does not run
//!    `str.format`.** A placeholder naming no key is left as it stands where
//!    upstream raises `KeyError`; a non-string value is rendered by
//!    `serde_json` (so a bool reads `true`, not `True`).
//! 6. **`ensure_unique_uuids` takes a [`MemoryGraphStore`].** It is the one
//!    helper here that needs a store (`utils.py:86`): the face-10 trait and
//!    its double landed in Y19 together with `graph_memory`'s post-processing,
//!    which is its first caller.
//! 7. **`batched` is `slice::chunks`.** A lazy generator of tuples has no Rust
//!    analogue worth wrapping; callers chunk the slice.
//! 8. **`with_metadata` is not mirrored.** It exists to carry a `concurrent
//!    .futures` mapping over to `asyncio` (`utils.py:41-74`); awaiting in a
//!    task and pairing the result with its metadata is written in place in
//!    Rust.

use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, SecondsFormat, Utc};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use uuid::Uuid;

use super::memory_graph_store::{GraphQuery, MemoryGraphStore};
use crate::common::exception::BaseError;

/// The units [`load_tz_offset`] and [`iso2timestamp`]'s second element count
/// in — 15 minutes (`utils.py:226,241`).
pub const TZ_OFFSET_UNITS_IN_SECONDS: i64 = 900;

/// Upstream's default `format_timestamp` format (`utils.py:159`).
pub const DEFAULT_TIMESTAMP_FORMAT: &str = "(%a) %Y/%b/%d %H:%M:%S";

/// What [`format_timestamp`] answers for the sentinel timestamp -1
/// (`utils.py:172`).
pub const UNKNOWN_DATETIME: &str = "Unknown Datetime";

// ---- get_uuid (utils.py:77) ----

/// `get_uuid` (`:77-83`) — a UUID4 as 32 lowercase hex characters, no dashes.
pub fn get_uuid() -> String {
    Uuid::new_v4().simple().to_string()
}

// ---- ensure_unique_uuids (utils.py:86) ----

/// `ensure_unique_uuids` (`:86-111`) — the ids, each renamed while it already
/// names a row of `collection`.
///
/// A falsy id becomes a fresh uuid first (`[_id or get_uuid() …]`, `:101`).
/// With `skip` set, the ids pass through (`:103-104`), which is what
/// `AddMemStrategy.skip_uuid_dedupe` is for. Nothing about the rows the ids
/// collide with changes — only this call's copy of the ids.
pub async fn ensure_unique_uuids(
    store: &dyn MemoryGraphStore,
    ids: &[String],
    collection: &str,
    skip: bool,
) -> Result<Vec<String>, BaseError> {
    let mut unique_ids: Vec<String> = ids
        .iter()
        .map(|id| {
            if id.is_empty() {
                get_uuid()
            } else {
                id.clone()
            }
        })
        .collect();
    if skip {
        return Ok(unique_ids);
    }
    if store.is_empty(collection) {
        return Ok(unique_ids);
    }
    // `:105` — the ids that already name a stored row.
    let mut duplicates = stored_uuids(store, collection, &unique_ids).await?;
    while !duplicates.is_empty() {
        let mut replacements = Vec::new();
        for duplicate in &duplicates {
            let replacement = get_uuid();
            // `unique_ids[unique_ids.index(dup)]` — the first occurrence.
            if let Some(position) = unique_ids.iter().position(|id| id == duplicate) {
                unique_ids[position] = replacement.clone();
            }
            replacements.push(replacement);
        }
        duplicates = stored_uuids(store, collection, &replacements).await?;
    }
    Ok(unique_ids)
}

/// The `query(collection, ids=…, output_fields=["uuid"])` half of
/// [`ensure_unique_uuids`] (`:106`, `:109`).
async fn stored_uuids(
    store: &dyn MemoryGraphStore,
    collection: &str,
    ids: &[String],
) -> Result<Vec<String>, BaseError> {
    let rows = store
        .query(GraphQuery {
            collection: collection.to_string(),
            ids: Some(ids.to_vec()),
            output_fields: Some(vec!["uuid".to_string()]),
            ..GraphQuery::default()
        })
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| row.get("uuid").and_then(Value::as_str).map(str::to_string))
        .collect())
}

// ---- get_current_utc_timestamp (utils.py:150) ----

/// `get_current_utc_timestamp` (`:150-156`) — the current UNIX timestamp in
/// seconds.
pub fn get_current_utc_timestamp() -> i64 {
    Utc::now().timestamp()
}

// ---- safe_datetime_from_timestamp (utils.py:143) ----

/// `safe_datetime_from_timestamp` (`:143-147`) — a UNIX timestamp in `tz`.
pub fn safe_datetime_from_timestamp(timestamp: i64, tz: FixedOffset) -> DateTime<FixedOffset> {
    DateTime::from_timestamp(timestamp, 0)
        .expect("every i64 second is a representable instant")
        .with_timezone(&tz)
}

// ---- format_timestamp (utils.py:159) ----

/// `format_timestamp` (`:159-172`) — a UNIX timestamp as
/// `"(Wed) 2025/Sep/10 15:56:53"`, or [`UNKNOWN_DATETIME`] for -1.
pub fn format_timestamp(t: i64, tz: FixedOffset, fmt: &str) -> String {
    if t == -1 {
        return UNKNOWN_DATETIME.to_string();
    }
    safe_datetime_from_timestamp(t, tz).format(fmt).to_string()
}

// ---- format_timestamp_iso (utils.py:175) ----

/// `format_timestamp_iso` (`:175-188`) — a UNIX timestamp as
/// `"2025-09-10T15:56:53+08:00"`, or [`UNKNOWN_DATETIME`] for -1. A `None`
/// zone drops the suffix, as upstream's `tz=None` does.
pub fn format_timestamp_iso(t: i64, tz: Option<FixedOffset>) -> String {
    if t == -1 {
        return UNKNOWN_DATETIME.to_string();
    }
    let instant =
        DateTime::from_timestamp(t, 0).expect("every i64 second is a representable instant");
    match tz {
        Some(tz) => instant
            .with_timezone(&tz)
            .to_rfc3339_opts(SecondsFormat::Secs, false),
        None => instant.naive_utc().format("%Y-%m-%dT%H:%M:%S").to_string(),
    }
}

// ---- iso2timestamp (utils.py:191) ----

/// `iso2timestamp` (`:191-207`) — an ISO 8601 time as
/// `(unix_timestamp, offset_units)`, or `(-1, 0)` when it does not parse.
pub fn iso2timestamp(iso_str: &str) -> (i64, i64) {
    // `:202` — a day ending at 24:00:00 is stored as the last second of it.
    let normalized = iso_str.replace("24:00:00", "23:59:59");
    // `:202` — a trailing "+" with no offset is dropped.
    let normalized = normalized.strip_suffix('+').unwrap_or(&normalized);
    match parse_iso(normalized) {
        Some(converted) => converted,
        None => {
            log::error!("[memory] Graph Store: invalid iso -> timestamp conversion ({iso_str})");
            (-1, 0)
        }
    }
}

/// The parse half of [`iso2timestamp`] (divergence 4).
fn parse_iso(text: &str) -> Option<(i64, i64)> {
    const OFFSET_FORMATS: [&str; 4] = [
        "%Y-%m-%dT%H:%M:%S%z",
        "%Y-%m-%dT%H:%M:%S%.f%z",
        "%Y-%m-%d %H:%M:%S%z",
        "%Y-%m-%d %H:%M:%S%.f%z",
    ];

    if let Ok(datetime) = DateTime::parse_from_rfc3339(text) {
        return Some((datetime.timestamp(), offset_units(datetime.offset())));
    }
    for format in OFFSET_FORMATS {
        if let Ok(datetime) = DateTime::parse_from_str(text, format) {
            return Some((datetime.timestamp(), offset_units(datetime.offset())));
        }
    }
    // A naive time is taken as UTC, the reading upstream's
    // `datetime(1970, 1, 1)` subtraction gives it, and carries offset 0
    // because a naive datetime has no `tzname()` (`:204`).
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(text, format) {
            return Some((naive.and_utc().timestamp(), 0));
        }
    }
    let date = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    Some((date.and_hms_opt(0, 0, 0)?.and_utc().timestamp(), 0))
}

/// The store's offset unit (`utils.py:236` writes it, `:241` reads it).
fn offset_units(offset: &FixedOffset) -> i64 {
    i64::from(offset.local_minus_utc()) / TZ_OFFSET_UNITS_IN_SECONDS
}

// ---- load_stored_time_from_db (utils.py:210) ----

/// `load_stored_time_from_db` (`:210-223`) — a stored timestamp and its offset
/// back into a datetime; `None` for the -1 sentinel.
pub fn load_stored_time_from_db(timestamp: i64, offset: i64) -> Option<DateTime<FixedOffset>> {
    if timestamp == -1 {
        return None;
    }
    Some(safe_datetime_from_timestamp(
        timestamp,
        load_tz_offset(offset),
    ))
}

/// `_load_tz_offset` (`:239-242`, divergence 3) — the offset unit back into a
/// zone.
fn load_tz_offset(offset_units: i64) -> FixedOffset {
    FixedOffset::east_opt((offset_units * TZ_OFFSET_UNITS_IN_SECONDS) as i32)
        .unwrap_or_else(|| FixedOffset::east_opt(0).expect("UTC is a valid offset"))
}

// ---- format_list_of_messages (utils.py:113) ----

/// `format_list_of_messages` (`:113-132`) — a conversation rendered through
/// `template`, `role` first replaced through `role_replace`.
pub fn format_list_of_messages(
    messages: &[Map<String, Value>],
    role_replace: Option<&BTreeMap<String, String>>,
    template: &str,
) -> String {
    let mut result = String::new();
    for message in messages {
        let role = message.get("role").and_then(Value::as_str).unwrap_or("");
        let role = role_replace
            .and_then(|replacements| replacements.get(role))
            .map(String::as_str)
            .unwrap_or(role);

        // `:129-131` — `role` comes from the substituted value, the remaining
        // keys from the message itself (`msg.pop("role", "")`).
        let mut values: BTreeMap<&str, String> = BTreeMap::new();
        values.insert("role", role.to_string());
        for (key, value) in message {
            if key == "role" {
                continue;
            }
            values.insert(key.as_str(), render_value(value));
        }
        result.push_str(&apply_template(template, &values));
    }
    result
}

/// Python `str(value)` for the values a message carries (divergence 5). Also
/// the rendering the extraction prompt helpers use for a stored entity's
/// fields (`extraction/prompts/entity_extraction/base.py:115`).
pub(crate) fn render_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Substitute `{key}` for the keys in `values`, leaving anything unknown as it
/// stands (divergence 5). Also the substitution the extraction prompt helpers
/// build their one-line formats with.
pub(crate) fn apply_template(template: &str, values: &BTreeMap<&str, String>) -> String {
    let mut result = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        let Some(end_offset) = rest[start..].find('}') else {
            break;
        };
        let end = start + end_offset;
        let key = &rest[start + 1..end];
        result.push_str(&rest[..start]);
        match values.get(key) {
            Some(value) => result.push_str(value),
            None => result.push_str(&rest[start..=end]),
        }
        rest = &rest[end + 1..];
    }
    result.push_str(rest);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn utc() -> FixedOffset {
        FixedOffset::east_opt(0).expect("UTC")
    }

    #[test]
    fn a_generated_uuid_is_32_lowercase_hex_characters() {
        // utils.py:77-83 — `uuid.uuid4().hex`.
        let uuid = get_uuid();
        assert_eq!(uuid.len(), 32);
        assert!(uuid
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_ne!(uuid, get_uuid());
    }

    #[test]
    fn the_current_timestamp_is_in_seconds() {
        // utils.py:150-156.
        let now = get_current_utc_timestamp();
        assert!((1_700_000_000..4_000_000_000).contains(&now), "{now}");
    }

    #[test]
    fn the_unknown_sentinel_is_spelled_out() {
        // utils.py:170-172, :186-188.
        assert_eq!(
            format_timestamp(-1, utc(), DEFAULT_TIMESTAMP_FORMAT),
            "Unknown Datetime"
        );
        assert_eq!(format_timestamp_iso(-1, Some(utc())), "Unknown Datetime");
    }

    #[test]
    fn a_timestamp_formats_like_upstream() {
        // utils.py:159-171 — the default format is "(%a) %Y/%b/%d %H:%M:%S".
        assert_eq!(
            format_timestamp(0, utc(), DEFAULT_TIMESTAMP_FORMAT),
            "(Thu) 1970/Jan/01 00:00:00"
        );
        // A pre-1970 instant is formatted, not refused (divergence 1).
        assert_eq!(
            format_timestamp(-5, utc(), DEFAULT_TIMESTAMP_FORMAT),
            "(Wed) 1969/Dec/31 23:59:55"
        );
    }

    #[test]
    fn an_iso_timestamp_keeps_its_offset_suffix() {
        // utils.py:175-188 — `isoformat(timespec="seconds")`.
        assert_eq!(
            format_timestamp_iso(0, Some(utc())),
            "1970-01-01T00:00:00+00:00"
        );
        // The "+00:00" suffix would be omitted if tz=None.
        assert_eq!(format_timestamp_iso(0, None), "1970-01-01T00:00:00");

        let beijing = FixedOffset::east_opt(8 * 3600).expect("+08:00");
        assert_eq!(
            format_timestamp_iso(1_757_491_013, Some(beijing)),
            "2025-09-10T15:56:53+08:00"
        );
    }

    #[test]
    fn an_iso_time_becomes_a_timestamp_and_a_quarter_hour_offset() {
        // utils.py:191-207 — the offset is in units of 15 min.
        assert_eq!(
            iso2timestamp("2025-09-10T15:56:53+08:00"),
            (1_757_491_013, 32)
        );
        // A naive time is UTC with no offset.
        assert_eq!(iso2timestamp("2025-09-10T15:56:53"), (1_757_519_813, 0));
        assert_eq!(iso2timestamp("2025-09-10 15:56:53"), (1_757_519_813, 0));
        // "Z" is UTC.
        assert_eq!(iso2timestamp("1970-01-01T00:00:00Z"), (0, 0));
    }

    #[test]
    fn a_midnight_ending_day_is_its_last_second() {
        // utils.py:202 — "24:00:00" is replaced with "23:59:59".
        assert_eq!(iso2timestamp("2025-09-10T24:00:00"), (1_757_548_799, 0));
    }

    #[test]
    fn a_trailing_plus_is_dropped() {
        // utils.py:202 — `.removesuffix("+")`.
        assert_eq!(iso2timestamp("2025-09-10T15:56:53+"), (1_757_519_813, 0));
    }

    #[test]
    fn an_unparseable_iso_time_is_the_sentinel() {
        // utils.py:205-207 — `(-1, 0)` after the error log.
        assert_eq!(iso2timestamp("not a time"), (-1, 0));
        assert_eq!(iso2timestamp(""), (-1, 0));
    }

    #[test]
    fn a_stored_time_round_trips_through_its_offset() {
        // utils.py:210-223, :239-242.
        assert_eq!(load_stored_time_from_db(-1, 0), None);

        let beijing = FixedOffset::east_opt(8 * 3600).expect("+08:00");
        assert_eq!(
            load_stored_time_from_db(0, 32),
            Some(safe_datetime_from_timestamp(0, beijing))
        );

        // The two halves agree: what `iso2timestamp` splits, the loader joins.
        let (timestamp, offset) = iso2timestamp("2025-09-10T15:56:53+08:00");
        assert_eq!(
            load_stored_time_from_db(timestamp, offset)
                .expect("stored")
                .to_rfc3339_opts(SecondsFormat::Secs, false),
            "2025-09-10T15:56:53+08:00"
        );
    }

    #[test]
    fn messages_are_rendered_through_the_default_template() {
        // utils.py:113-132 — "{role}: {content}\n".
        let messages = vec![
            json!({"role": "user", "content": "hello"}),
            json!({"role": "assistant", "content": "hi"}),
        ];
        let messages: Vec<Map<String, Value>> = messages
            .into_iter()
            .map(|message| message.as_object().expect("object").clone())
            .collect();

        assert_eq!(
            format_list_of_messages(&messages, None, "{role}: {content}\n"),
            "user: hello\nassistant: hi\n"
        );
    }

    #[test]
    fn a_role_is_replaced_and_the_others_are_left_alone() {
        // utils.py:127-131 — `role_replace.get(role, role)`.
        let messages = vec![json!({"role": "assistant", "content": "hi"})];
        let messages: Vec<Map<String, Value>> = messages
            .into_iter()
            .map(|message| message.as_object().expect("object").clone())
            .collect();
        let replacements: BTreeMap<String, String> =
            [("assistant".to_string(), "Writing Assistant".to_string())]
                .into_iter()
                .collect();

        assert_eq!(
            format_list_of_messages(&messages, Some(&replacements), "{role}: {content}\n"),
            "Writing Assistant: hi\n"
        );
        // A role the map does not name is used as it stands.
        assert_eq!(
            format_list_of_messages(&messages, None, "{role}: {content}\n"),
            "assistant: hi\n"
        );
    }

    #[test]
    fn a_template_may_name_any_message_key() {
        // `**msg` (utils.py:131) — the whole message, minus the popped role.
        let messages = vec![json!({"role": "user", "content": "hi", "name": "Alice", "turn": 2})];
        let messages: Vec<Map<String, Value>> = messages
            .into_iter()
            .map(|message| message.as_object().expect("object").clone())
            .collect();

        assert_eq!(
            format_list_of_messages(&messages, None, "{name} ({turn}) {role}: {content}"),
            "Alice (2) user: hi"
        );
        // An unknown placeholder is left as it stands (divergence 5).
        assert_eq!(
            format_list_of_messages(&messages, None, "{unknown}"),
            "{unknown}"
        );
    }

    fn seeding_store() -> crate::memory::graph::testing::InMemoryGraphStore {
        use crate::memory::graph::graph_object::Entity;
        use crate::memory::graph::memory_graph_store::GraphAddOptions;

        let store = crate::memory::graph::testing::InMemoryGraphStore::new();
        let mut alice = Entity::new("taken", 0);
        alice.name = "Alice".to_string();
        futures::executor::block_on(store.add_entity(&[alice], GraphAddOptions::buffered(false)))
            .expect("seeds");
        store
    }

    #[tokio::test]
    async fn a_taken_uuid_is_renamed_and_an_empty_one_is_filled_in() {
        // utils.py:86-111.
        use crate::memory::graph::memory_graph_store::ENTITY_COLLECTION;

        let store = seeding_store();
        let resolved = ensure_unique_uuids(
            &store,
            &["taken".to_string(), String::new()],
            ENTITY_COLLECTION,
            false,
        )
        .await
        .expect("resolves");

        // :100-105 — "taken" names a stored row, so it is replaced.
        assert_ne!(resolved[0], "taken");
        assert_eq!(resolved[0].len(), 32);
        // :88-93 — an empty id is filled in before any lookup.
        assert_eq!(resolved[1].len(), 32);

        // :106-109 — the replacements are checked in turn, and these are free.
        let again = ensure_unique_uuids(&store, &resolved, ENTITY_COLLECTION, false)
            .await
            .expect("resolves");
        assert_eq!(again, resolved);
    }

    #[tokio::test]
    async fn skip_short_circuits_before_the_store_is_read() {
        // utils.py:95-97 — `if skip: return unique_ids`.
        use crate::memory::graph::memory_graph_store::ENTITY_COLLECTION;

        let store = seeding_store();
        let resolved = ensure_unique_uuids(&store, &["taken".to_string()], ENTITY_COLLECTION, true)
            .await
            .expect("resolves");
        assert_eq!(resolved, vec!["taken".to_string()]);
    }

    #[tokio::test]
    async fn an_empty_collection_needs_no_lookup() {
        // utils.py:98-99 — `if store.is_empty(collection)`.
        use crate::memory::graph::memory_graph_store::ENTITY_COLLECTION;

        let store = crate::memory::graph::testing::InMemoryGraphStore::new();
        let resolved = ensure_unique_uuids(&store, &["a".to_string()], ENTITY_COLLECTION, false)
            .await
            .expect("resolves");
        assert_eq!(resolved, vec!["a".to_string()]);
    }
}
