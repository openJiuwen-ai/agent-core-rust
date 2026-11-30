//! The coding memory's markdown frontmatter — the port of
//! `openjiuwen/core/memory/lite/frontmatter.py`.
//!
//! `lite` stores one memory per `.md` file, with a `---`-fenced YAML-ish header
//! holding `name` / `description` / `type` plus the two timestamps. The parser
//! here is deliberately **not** a YAML parser: upstream reads flat `key: value`
//! lines only (no nesting, no quoting, no lists), and the round trip
//! [`rebuild_content_with_frontmatter`] writes back what
//! [`parse_frontmatter`] read.
//!
//! # Divergences (documented)
//!
//! 1. **The mapping is `IndexMap<String, String>`.** Upstream's `Dict[str, str]`
//!    keeps insertion order and so does this, which matters because
//!    [`rebuild_content_with_frontmatter`] writes the file lines in map order.
//!    `Map::insert` keeps an existing key's position, matching Python's
//!    `d[k] = v`.
//! 2. **[`validate_frontmatter`] returns `Result<(), String>`**, not
//!    upstream's `(bool, str)`. The message is only ever read when the check
//!    fails (`manager.py` logs it), so the tuple's success arm carries nothing.
//! 3. **`enrich_frontmatter` takes `&mut`.** Upstream mutates the dict in place
//!    and returns it; the `&mut` signature states that.
//! 4. **"Today" is local time.** `datetime.date.today()` is the local date;
//!    [`today`] uses `chrono::Local` rather than `Utc`, which would flip the
//!    date for up to a day's worth of hours around midnight.
//! 5. **The `type` message is the exact upstream text.** It interpolates
//!    Python's tuple repr — `type must be one of: ('user', 'feedback',
//!    'project', 'reference')` — so [`VALID_TYPES_REPR`] is a literal rather
//!    than a join, and the message is byte-identical.

use indexmap::IndexMap;

/// Python `VALID_TYPES` (`frontmatter.py:10`).
pub const VALID_TYPES: [&str; 4] = ["user", "feedback", "project", "reference"];

/// Python's `str(VALID_TYPES)` — the exact text of divergence 5.
const VALID_TYPES_REPR: &str = "('user', 'feedback', 'project', 'reference')";

/// Upstream's `Dict[str, str]` (divergence 1).
pub type Frontmatter = IndexMap<String, String>;

/// Python `parse_frontmatter` (`frontmatter.py:13`) — `None` when the content
/// has no complete `---` fence or the fenced block holds no `key: value` line.
pub fn parse_frontmatter(content: &str) -> Option<Frontmatter> {
    let content = content.trim();
    if !content.starts_with("---") {
        return None;
    }
    // `content.find("---", 3)` — the search starts past the opening fence.
    let end = content[3..].find("---")? + 3;

    let mut result = Frontmatter::new();
    for line in content[3..end].trim().split('\n') {
        // Python `partition(":")` splits at the first colon; a line without one
        // is skipped entirely.
        if let Some((key, value)) = line.split_once(':') {
            result.insert(key.trim().to_string(), value.trim().to_string());
        }
    }

    if result.is_empty() {
        None
    } else {
        Some(result)
    }
}

/// Python `validate_frontmatter` (`frontmatter.py:25`) — the three required
/// fields, then the `type` membership check (divergence 2, 5).
pub fn validate_frontmatter(fm: &Frontmatter) -> Result<(), String> {
    for field in ["name", "description", "type"] {
        // `if not fm.get(field):` — absent and `""` both fail.
        if fm.get(field).is_none_or(String::is_empty) {
            return Err(format!("Missing required field: {field}"));
        }
    }
    if !VALID_TYPES.contains(&fm["type"].as_str()) {
        return Err(format!("type must be one of: {VALID_TYPES_REPR}"));
    }
    Ok(())
}

/// Python `enrich_frontmatter` (`frontmatter.py:35`) — `created_at` on
/// creation only, `updated_at` on every write (divergences 3, 4).
pub fn enrich_frontmatter(fm: &mut Frontmatter, is_edit: bool) {
    let today = today();
    if !is_edit {
        fm.entry("created_at".to_string()).or_insert(today.clone());
    }
    fm.insert("updated_at".to_string(), today);
}

/// Python `rebuild_content_with_frontmatter` (`frontmatter.py:43`) — the
/// fenced header in map order, then a blank line, then the body (if any).
pub fn rebuild_content_with_frontmatter(content: &str, fm: &Frontmatter) -> String {
    let body = extract_body(content);

    let mut fm_lines = vec!["---".to_string()];
    for (key, value) in fm {
        fm_lines.push(format!("{key}: {value}"));
    }
    fm_lines.push("---".to_string());

    let mut parts = vec![fm_lines.join("\n")];
    if !body.is_empty() {
        parts.push(body);
    }
    parts.join("\n\n")
}

/// Python `_extract_body` (`frontmatter.py:55`) — the text after the closing
/// fence, or the whole (stripped) content when there is no frontmatter.
///
/// `pub(crate)` because the coding-memory tool ops import it, as upstream's
/// `coding_memory_tool_ops.py:22` imports `_extract_body`.
pub(crate) fn extract_body(content: &str) -> String {
    let content = content.trim();
    if !content.starts_with("---") {
        return content.to_string();
    }
    let Some(end) = content[3..].find("---").map(|index| index + 3) else {
        return String::new();
    };
    content[end + 3..].trim().to_string()
}

/// Python `datetime.date.today().isoformat()` (divergence 4).
fn today() -> String {
    chrono::Local::now()
        .date_naive()
        .format("%Y-%m-%d")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frontmatter(pairs: &[(&str, &str)]) -> Frontmatter {
        pairs
            .iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect()
    }

    #[test]
    fn a_fenced_header_parses_into_key_value_pairs() {
        // frontmatter.py:16-23.
        let fm = parse_frontmatter(
            "---\nname: a-note\ndescription: a short description\ntype: feedback\n---\nbody\n",
        )
        .expect("frontmatter");
        assert_eq!(
            fm,
            frontmatter(&[
                ("name", "a-note"),
                ("description", "a short description"),
                ("type", "feedback"),
            ])
        );
    }

    #[test]
    fn the_value_keeps_its_colons() {
        // frontmatter.py:21 — `partition(":")` splits at the first one only.
        let fm = parse_frontmatter("---\ndescription: a: b: c\n---\n").expect("frontmatter");
        assert_eq!(fm["description"], "a: b: c");
    }

    #[test]
    fn a_header_without_a_colon_is_not_frontmatter() {
        // frontmatter.py:22-24 — no parsed line leaves the dict empty, and
        // `return result if result else None` answers None.
        assert_eq!(parse_frontmatter("---\nnot a pair\n---\n"), None);
        assert_eq!(parse_frontmatter("no fence at all"), None);
        assert_eq!(parse_frontmatter("---\nname: a\n"), None, "unterminated");
    }

    #[test]
    fn surrounding_whitespace_is_trimmed() {
        // frontmatter.py:14,23 — `content.strip()` and `key.strip()` /
        // `value.strip()`.
        let fm = parse_frontmatter("\n\n  ---\n  name : a-note  \n---\n").expect("frontmatter");
        assert_eq!(fm["name"], "a-note");
    }

    #[test]
    fn validation_names_the_first_missing_field() {
        // frontmatter.py:26-29 — name, description, type, in that order.
        assert_eq!(
            validate_frontmatter(&frontmatter(&[])).unwrap_err(),
            "Missing required field: name"
        );
        assert_eq!(
            validate_frontmatter(&frontmatter(&[("name", "a")])).unwrap_err(),
            "Missing required field: description"
        );
        assert_eq!(
            validate_frontmatter(&frontmatter(&[("name", "a"), ("description", "d")])).unwrap_err(),
            "Missing required field: type"
        );
        // An empty string is falsy upstream, so it counts as missing.
        assert_eq!(
            validate_frontmatter(&frontmatter(&[("name", ""), ("description", "d")])).unwrap_err(),
            "Missing required field: name"
        );
    }

    #[test]
    fn an_unknown_type_reports_pythons_tuple_repr() {
        // frontmatter.py:30-31 — the message is `f"type must be one of:
        // {VALID_TYPES}"` (divergence 5).
        let fm = frontmatter(&[("name", "a"), ("description", "d"), ("type", "note")]);
        assert_eq!(
            validate_frontmatter(&fm).unwrap_err(),
            "type must be one of: ('user', 'feedback', 'project', 'reference')"
        );

        for valid in VALID_TYPES {
            let fm = frontmatter(&[("name", "a"), ("description", "d"), ("type", valid)]);
            assert!(validate_frontmatter(&fm).is_ok(), "{valid}");
        }
    }

    #[test]
    fn enrichment_stamps_created_and_updated_at() {
        // frontmatter.py:35-41 — a create sets both; an edit only moves
        // `updated_at` (divergence 3).
        let today = today();
        assert_eq!(today.len(), 10, "ISO date: {today}");

        let mut created = frontmatter(&[("name", "a")]);
        enrich_frontmatter(&mut created, false);
        assert_eq!(created["created_at"], today);
        assert_eq!(created["updated_at"], today);

        let mut edited = frontmatter(&[("name", "a"), ("created_at", "2000-01-01")]);
        enrich_frontmatter(&mut edited, true);
        assert_eq!(edited["created_at"], "2000-01-01");
        assert_eq!(edited["updated_at"], today);
    }

    #[test]
    fn enrichment_in_create_mode_keeps_an_existing_created_at() {
        // test_conflict_resolution.py:140-152 — `created_at` is only filled
        // when absent, in either mode (frontmatter.py:37-41).
        let today = today();
        let mut fm = frontmatter(&[
            ("name", "a"),
            ("created_at", "2026-01-01"),
            ("updated_at", "2026-01-01"),
        ]);
        enrich_frontmatter(&mut fm, false);
        assert_eq!(fm["created_at"], "2026-01-01");
        assert_eq!(fm["updated_at"], today);
    }

    #[test]
    fn extract_body_answers_everything_after_the_closing_fence() {
        // test_conflict_resolution.py:171-207 — the four shapes of
        // `_extract_body`: a fenced body, no fence at all, an empty body, and
        // the strip that trims both ends.
        assert_eq!(
            extract_body("---\nname: a\n---\n\nThis is the body.\nTwo lines.\n"),
            "This is the body.\nTwo lines."
        );
        assert_eq!(
            extract_body("This is pure body content."),
            "This is pure body content."
        );
        assert_eq!(extract_body("---\nname: a\n---"), "");
        assert_eq!(extract_body("---\nname: a\n---\n\n  Trimmed  "), "Trimmed");
    }

    #[test]
    fn rebuilding_writes_the_header_in_map_order_then_the_body() {
        // frontmatter.py:43-53 — the fence, the pairs, the fence, a blank
        // line, the body.
        let fm = frontmatter(&[("name", "a"), ("type", "user")]);
        assert_eq!(
            rebuild_content_with_frontmatter("---\nname: a\n---\nold body\n", &fm),
            "---\nname: a\ntype: user\n---\n\nold body"
        );
    }

    #[test]
    fn rebuilding_without_a_body_stops_at_the_closing_fence() {
        // frontmatter.py:51-53 — `if body:` skips the empty second part.
        let fm = frontmatter(&[("name", "a")]);
        assert_eq!(
            rebuild_content_with_frontmatter("---\nname: a\n---\n", &fm),
            "---\nname: a\n---"
        );
    }

    #[test]
    fn an_unfenced_file_is_all_body() {
        // frontmatter.py:58-59 — `_extract_body` returns the content itself.
        let fm = frontmatter(&[("name", "a")]);
        assert_eq!(
            rebuild_content_with_frontmatter("just prose", &fm),
            "---\nname: a\n---\n\njust prose"
        );
    }
}
