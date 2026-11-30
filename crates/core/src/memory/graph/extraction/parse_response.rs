//! Parsing an LLM response into JSON — the port of
//! `openjiuwen/core/memory/graph/extraction/parse_response.py`.
//!
//! Two attempts, in order ([`parse_json`]): the fenced code blocks of the
//! response, then — for a response that is a bare (or truncated) JSON document
//! — the first `[`/`{` found in it ([`raw_decode_json`]). The caller turns
//! whatever comes back into a list with [`ensure_list`].
//!
//! # Divergences (documented)
//!
//! 1. **`must_contain_key`'s branch answers the empty object.** Upstream's
//!    `try_get_key` (`:75-82`) is meant to fuzzy-match a required key against
//!    the parsed result, but it is called with `src=result` *after*
//!    `result = dict()` (`:34,62`), so its `difflib` lookup always runs against
//!    an empty map and always answers `None` — the branch returns `{}` and
//!    nothing else. The port keeps the observable behaviour and drops
//!    `try_get_key` and its `difflib` dependency, which nothing else uses.
//! 2. **The branch is unreachable from the engine.** It runs only when
//!    `output_schema.get("json_schema", output_schema).get("required")` is
//!    truthy (`:23-24`), and every caller passes
//!    [`ModelSpec::response_format`](super::base::ModelSpec::response_format) —
//!    an envelope whose `required` sits one level deeper, inside `schema`. It
//!    is ported because the function is public and the extraction entry points
//!    take a caller-supplied schema (see the align table).
//! 3. **`must_contain_key` is [`Option`]`<`[`Vec`]`<`[`String`]`>>`, empty
//!    reads as absent.** Upstream tests truthiness (`if must_contain_key:`), so
//!    a `required` of `[]` takes the same path as no `required` at all; the
//!    port normalizes an empty list to `None`. A `required` that is not an
//!    array of strings is likewise `None` — upstream would iterate it and
//!    raise on the first non-string key (`:35-36`).
//! 4. **Offsets are byte offsets.** `REGEX_FIND_CODE_BLOCK` / `REGEX_FIND_JSON_START`
//!    report character offsets into a Python `str`; the port walks
//!    [`char_indices`](str::char_indices). The `[`/`{` positions agree — both
//!    count from the same characters — and the truncation slice is taken on
//!    the `},` byte offset, which is the same cut.
//! 5. **A truncated candidate that starts past its own end is skipped.**
//!    `raw_decode(candidate, index)` with an `index` beyond a *shortened*
//!    candidate raises `IndexError` out of upstream's `try` (only
//!    `JSONDecodeError` is caught, `:70`); the port's slice lookup answers
//!    `None` and the loop moves on.
//! 6. **The decoder is `serde_json`, not `json` with `strict=False`.**
//!    `JSON_DECODER` (`:16`) accepts raw control characters inside a string
//!    and the bare `NaN` / `Infinity` / `-Infinity` constants; `serde_json`
//!    accepts neither, so a response carrying them is skipped rather than
//!    parsed. Everything the extraction prompts ask the model for — plain
//!    JSON, an extra code fence, a trailing comma — parses the same.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::memory::graph::extraction::custom_types::JsonLike;

/// `REGEX_FIND_CODE_BLOCK` (`parse_response.py:18`) — a fenced block whose
/// info string is empty or a bare word.
const CODE_BLOCK_PATTERN: &str = r"(?s)```([A-Za-z]*)\s*\n(.*?)```";

// ---- parse_json (parse_response.py:21) ----

/// `parse_json` (`:21-45`) — the first JSON document in `resp`, first out of
/// its code blocks, then out of the text itself.
///
/// `output_schema` is upstream's `dict` — the `response_format` envelope or a
/// bare schema (`:23-24`, divergence 2).
pub fn parse_json(resp: &str, output_schema: Option<&Value>) -> Option<JsonLike> {
    let must_contain_key = required_keys(output_schema);
    for captures in code_block_pattern().captures_iter(resp) {
        let block_type = captures
            .get(1)
            .expect("the language group")
            .as_str()
            .to_lowercase();
        if !block_type.is_empty() && block_type != "json" {
            continue;
        }
        let Ok(result) = serde_json::from_str::<Value>(captures.get(2).expect("the body").as_str())
        else {
            continue;
        };
        if must_contain_key.is_some() {
            if result.is_object() {
                // `:34-39` — the emptied dict (divergence 1).
                return Some(Value::Object(Map::new()));
            }
            continue;
        }
        return Some(result);
    }
    raw_decode_json(resp, must_contain_key.as_deref())
}

/// `output_schema.get("json_schema", output_schema).get("required")`
/// (`:23-24`), normalized (divergence 3).
fn required_keys(output_schema: Option<&Value>) -> Option<Vec<String>> {
    let schema = output_schema?;
    let inner = schema.get("json_schema").unwrap_or(schema);
    let required = inner.get("required")?.as_array()?;
    let keys: Vec<String> = required
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if keys.is_empty() {
        None
    } else {
        Some(keys)
    }
}

// ---- raw_decode_json (parse_response.py:48) ----

/// `_raw_decode_json` (`:48-72`) — the first value that `raw_decode` reads
/// from a `[`/`{` in `resp`, over the response and its `},`-truncated
/// rewriting (`:52-54`).
pub fn raw_decode_json(resp: &str, must_contain_key: Option<&[String]>) -> Option<JsonLike> {
    let mut candidates = vec![resp.to_string()];
    // `:52-54` — a truncated relation list, closed into `…}]`. A `},` at
    // offset 0 is skipped, as `> 0` does.
    if let Some(last_relation_idx) = resp.rfind("},") {
        if last_relation_idx > 0 {
            candidates.push(format!("{}}}]", &resp[..last_relation_idx]));
        }
    }

    for (start, character) in resp.char_indices() {
        if character != '[' && character != '{' {
            continue;
        }
        for candidate in &candidates {
            let Some(rest) = candidate.get(start..) else {
                // The rewriting is shorter than the response and the start
                // falls past its end (divergence 5).
                continue;
            };
            let Some(result) = raw_decode(rest) else {
                continue;
            };
            if must_contain_key.is_some() {
                if result.is_object() {
                    // `:62-67` — the emptied dict (divergence 1).
                    return Some(Value::Object(Map::new()));
                }
                continue;
            }
            return Some(result);
        }
    }
    None
}

/// `JSON_DECODER.raw_decode(s)[0]` (`:59`) — the first JSON value in `s`,
/// trailing text ignored.
///
/// Public because the truncation rewriting above is the only caller, but the
/// read itself is the plain one: a stream of one value, as `raw_decode` is.
fn raw_decode(s: &str) -> Option<Value> {
    serde_json::Deserializer::from_str(s)
        .into_iter::<Value>()
        .next()
        .and_then(Result::ok)
}

// ---- ensure_list (parse_response.py:85) ----

/// `ensure_list` (`:85-93`) — a list as it stands, a one-entry object
/// carrying a list as that list, anything else wrapped.
pub fn ensure_list(obj: Value) -> Vec<Value> {
    match obj {
        Value::Array(items) => items,
        Value::Object(object) if object.len() == 1 => {
            let only = object
                .values()
                .next()
                .expect("a one-entry object has a value");
            match only {
                // `:90-92` — the list the one entry carries.
                Value::Array(items) => items.clone(),
                // `:93` — the object itself, not the value it carries.
                _ => vec![Value::Object(object)],
            }
        }
        other => vec![other],
    }
}

/// `REGEX_FIND_CODE_BLOCK` (`:18`).
fn code_block_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(CODE_BLOCK_PATTERN).expect("a literal pattern"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_fenced_json_block_is_decoded() {
        // parse_response.py:27-31 — the "json" info string.
        let response = "Sure!\n```json\n{\"extracted_entities\": [{\"name\": \"Alice\"}]}\n```\n";
        assert_eq!(
            parse_json(response, None),
            Some(json!({"extracted_entities": [{"name": "Alice"}]}))
        );
    }

    #[test]
    fn an_untyped_fenced_block_is_decoded() {
        // parse_response.py:30 — `not code_block_type`.
        assert_eq!(parse_json("```\n[1, 2]\n```", None), Some(json!([1, 2])));
    }

    #[test]
    fn a_block_in_another_language_is_skipped() {
        // parse_response.py:30,42 — only `json` and the empty tag.
        let response = "```python\nprint(1)\n```";
        assert_eq!(parse_json(response, None), None);
    }

    #[test]
    fn a_broken_block_falls_through_to_the_next_one() {
        // parse_response.py:33-34 — a `JSONDecodeError` is swallowed.
        let response = "```json\n{not json}\n```\n```json\n{\"a\": 1}\n```";
        assert_eq!(parse_json(response, None), Some(json!({"a": 1})));
    }

    #[test]
    fn a_bare_object_is_raw_decoded() {
        // parse_response.py:45,56-59 — no fence, so the text is scanned.
        assert_eq!(
            parse_json("Here you go: {\"a\": 1} hope it helps", None),
            Some(json!({"a": 1}))
        );
        assert_eq!(
            parse_json("prefix [1, 2, 3] suffix", None),
            Some(json!([1, 2, 3]))
        );
    }

    #[test]
    fn a_truncated_relation_list_is_closed() {
        // parse_response.py:52-54 — `resp[:rfind("},")] + "}]"`. The whole
        // response is unterminated, so the rewriting is what parses.
        let response = "[{\"fact\": \"a\"}, {\"fact\": \"b\"";
        assert_eq!(parse_json(response, None), Some(json!([{"fact": "a"}])));
    }

    #[test]
    fn a_truncated_object_is_not_closed() {
        // The rewriting appends `}]` whatever it cut: a cut object stays
        // unterminated, and the scan falls to the `[` inside it, so what
        // answers is the relation list, not the object around it.
        let response = "{\"relations\": [{\"fact\": \"a\"}, {\"fact\": \"b\"";
        assert_eq!(parse_json(response, None), Some(json!([{"fact": "a"}])));
    }

    #[test]
    fn a_response_with_no_json_is_none() {
        // parse_response.py:45,72.
        assert_eq!(parse_json("nothing here", None), None);
        assert_eq!(parse_json("", None), None);
    }

    #[test]
    fn an_envelope_schema_carries_no_required_key() {
        // parse_response.py:23-24 — `required` sits under `schema`, so the
        // branch is not taken (divergence 2).
        let envelope = json!({
            "type": "json_schema",
            "json_schema": {
                "name": "EntityExtraction",
                "schema": {"type": "object", "required": ["extracted_entities"]},
                "strict": true,
            },
        });
        assert_eq!(
            parse_json(
                "```json\n{\"extracted_entities\": []}\n```",
                Some(&envelope)
            ),
            Some(json!({"extracted_entities": []}))
        );
    }

    #[test]
    fn a_bare_schema_with_required_answers_the_emptied_object() {
        // parse_response.py:32-39 — `result = dict()` (divergence 1).
        let schema = json!({"type": "object", "required": ["extracted_entities"]});
        assert_eq!(
            parse_json("```json\n{\"extracted_entities\": [1]}\n```", Some(&schema)),
            Some(json!({}))
        );
    }

    #[test]
    fn a_non_object_with_required_is_passed_over() {
        // parse_response.py:40 — `continue`, so the raw scan runs next; the
        // `{` of the single relation is what answers.
        let schema = json!({"required": ["extracted_entities"]});
        assert_eq!(
            parse_json("```json\n[{\"name\": \"Alice\"}]\n```", Some(&schema)),
            Some(json!({}))
        );
        // A bare list has no `{` to fall back to.
        assert_eq!(parse_json("```json\n[1]\n```", Some(&schema)), None);
    }

    #[test]
    fn an_empty_required_list_is_no_requirement() {
        // parse_response.py:23-24 — truthiness (divergence 3).
        let schema = json!({"type": "object", "required": []});
        assert_eq!(
            parse_json("```json\n{\"a\": 1}\n```", Some(&schema)),
            Some(json!({"a": 1}))
        );
    }

    #[test]
    fn a_list_stays_a_list() {
        // parse_response.py:87-88.
        assert_eq!(ensure_list(json!([1, 2])), vec![json!(1), json!(2)]);
    }

    #[test]
    fn a_one_entry_object_carrying_a_list_is_unwrapped() {
        // parse_response.py:89-92 — e.g. `{"relations": [...]}`.
        assert_eq!(
            ensure_list(json!({"relations": [{"a": 1}]})),
            vec![json!({"a": 1})]
        );
    }

    #[test]
    fn anything_else_is_wrapped() {
        // parse_response.py:93.
        assert_eq!(ensure_list(json!({"a": 1})), vec![json!({"a": 1})]);
        assert_eq!(
            ensure_list(json!({"a": 1, "b": 2})),
            vec![json!({"a": 1, "b": 2})]
        );
        assert_eq!(ensure_list(json!("text")), vec![json!("text")]);
        assert_eq!(ensure_list(json!(null)), vec![json!(null)]);
    }
}
