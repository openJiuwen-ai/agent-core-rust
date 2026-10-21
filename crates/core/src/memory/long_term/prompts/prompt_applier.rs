//! `PromptApplier` — the port of
//! `openjiuwen/core/memory/prompts/prompt_applier.py`.
//!
//! Every LLM call in the engine takes its prompt from here: the extractor's
//! fragment extraction (`process/extract/long_term_memory_extractor.py:38`) and
//! conversation analysis (`process/extract/memory_analyzer.py:73`), the
//! summary's semantic validation (`process/extract/generation.py:304`) and the
//! write-time conflict check (`manage/update/mem_update_checker.py:174`). Each
//! names a template by file prefix and hands over its variables; this type
//! turns that into the prompt text, parsing each template at most once.
//!
//! # Divergences (documented)
//!
//! 1. **No singleton (D6, §5.2).** Upstream is `metaclass=Singleton` with a
//!    class-level `_instance`; the port is a plain struct the engine holds. Its
//!    four call sites each write `PromptApplier()` and are handed the same
//!    object — the port's callers keep one handle instead (the engine, and
//!    `MemUpdateChecker`, `mem_update_checker.py:124`).
//! 2. **The templates are embedded, not read from the module's directory.**
//!    `_prompt_dir = Path(__file__).parent` (`:37`),
//!    `_get_prompt_file_path` (`:41-51`), `exists()` (`:73`) and
//!    `read_text(encoding="utf-8")` (`:76`) become [`ENGINE_TEMPLATES`], four
//!    `include_str!` constants. Nothing touches the filesystem: a deployment
//!    cannot lose a prompt, and no prefix can name a file outside the package.
//!    The class keeps upstream's seam — `_prompt_dir` is a *per-instance*
//!    attribute — as a per-instance table;
//!    [`PromptApplier::with_templates`] is that seam, and
//!    [`PromptApplier::new`] fills it with the four shipped templates.
//! 3. **A missing template is `PROMPT_TEMPLATE_NOT_FOUND` (180003), not
//!    `FileNotFoundError`** (`:74`, `:96`, `:129`). The port raises
//!    [`BaseError`] throughout; the message keeps upstream's wording and the
//!    `{prefix}.md` name it carried.
//! 4. **`apply` and `get_template` are synchronous.** Upstream's are plain
//!    `def`s (`:84`, `:118`) — nothing in this class awaits, and its callers
//!    await only the model call the prompt feeds. The port keeps them
//!    synchronous and guards the cache with a [`std::sync::Mutex`]; the
//!    critical section is a map lookup, and no `await` crosses it.
//! 5. **`get_template` answers a shared handle, not a borrow of the cache.**
//!    Upstream returns the cached object itself, so two calls for one prefix
//!    answer one object (`test_prompt_applier.py:158`). The port stores
//!    [`Arc`]`<`[`PromptTemplate`]`>` and hands out a clone of that handle, so
//!    the identity survives as `Arc::ptr_eq` while no caller can reach inside
//!    the cache through it.
//! 6. **`variables` is a `&`[`Value`].** Upstream annotates `Dict[str, str]`
//!    (`:84`) and forwards the dict to `PromptTemplate::format`, which ignores
//!    anything that is not a non-empty object (`template.py:65-66`). The port
//!    passes the caller's value straight through and lets that same rule
//!    decide; a key the template does not mention is ignored, and a placeholder
//!    with no value keeps its `{{key}}` literal (`assembler.py:109-115`).
//! 7. **`apply` answers the text content, or reports the template as
//!    invalid.** Upstream returns `template.format(variables).content`
//!    (`:100`) — a `str` for every template this class can load, since every
//!    source is markdown text (divergence 2). The port's [`PromptContent`] is
//!    an enum, so `apply` answers the `Text` arm and reports the other,
//!    unreachable one as `PROMPT_TEMPLATE_INVALID` (180004) rather than
//!    flattening a message list into a string.
//! 8. **`info`/`debug` tracing is dropped** (`:39`, `:68`, `:81`, `:101`,
//!    `:113`, `:116`). The port's memory modules log warnings and errors only
//!    (`codec/aes_storage_codec.rs`, `common/distributed_lock.rs`), and this
//!    class has neither.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::Value;

use crate::common::exception::{BaseError, StatusCode, build_error};
use crate::models::prompt::{PromptContent, PromptTemplate};

// ---- the shipped templates (prompts/*.md) ----

/// The four prompts the engine ships, embedded at compile time (divergence 2),
/// in file-name order.
///
/// The keys are the file prefixes upstream's four `apply` calls name
/// (`long_term_memory_extractor.py:38`, `memory_analyzer.py:73`,
/// `generation.py:304`, `mem_update_checker.py:174`); there is no
/// `.md` in them, exactly as upstream passes them.
pub const ENGINE_TEMPLATES: [(&str, &str); 4] = [
    (
        "fragment_memory_prompt",
        include_str!("fragment_memory_prompt.md"),
    ),
    (
        "memory_analysis_prompt",
        include_str!("memory_analysis_prompt.md"),
    ),
    (
        "memory_update_check",
        include_str!("memory_update_check.md"),
    ),
    (
        "semantic_validation",
        include_str!("semantic_validation.md"),
    ),
];

// ---- PromptApplier (prompt_applier.py:19) ----

/// Python `PromptApplier` (`prompt_applier.py:19`).
///
/// Upstream holds `_prompt_cache` over a directory of markdown files; the port
/// holds the cache over [`sources`](Self::with_templates), the embedded table
/// (divergence 2). The cache stays a cache: [`clear_cache`](Self::clear_cache)
/// drops parsed templates and the next call parses them again, which is why
/// upstream's tests can count re-reads (`test_prompt_applier.py:102-125`).
pub struct PromptApplier {
    /// The templates available by prefix — upstream's `_prompt_dir` (`:37`).
    sources: BTreeMap<String, String>,
    /// The parsed templates, one per prefix loaded so far — upstream's
    /// `_prompt_cache` (`:34`).
    cache: Mutex<BTreeMap<String, Arc<PromptTemplate>>>,
}

impl Default for PromptApplier {
    fn default() -> Self {
        Self::new()
    }
}

impl PromptApplier {
    /// `PromptApplier()` (`:31-39`) — an applier over the four templates the
    /// engine ships.
    pub fn new() -> Self {
        Self::with_templates(ENGINE_TEMPLATES)
    }

    /// An applier over a caller-supplied template table (divergence 2) — the
    /// port's form of pointing `_prompt_dir` (`:37`) somewhere else, and the
    /// seam upstream's tests reach through their `Path.read_text` patch.
    ///
    /// Each entry is a file prefix and the markdown `{prefix}.md` would hold;
    /// the last entry for a prefix wins.
    pub fn with_templates<I, P, C>(templates: I) -> Self
    where
        I: IntoIterator<Item = (P, C)>,
        P: Into<String>,
        C: Into<String>,
    {
        Self {
            sources: templates
                .into_iter()
                .map(|(prefix, content)| (prefix.into(), content.into()))
                .collect(),
            cache: Mutex::new(BTreeMap::new()),
        }
    }

    /// `apply` (`:84-102`) — the prompt text for `file_prefix`, with
    /// `variables` substituted.
    ///
    /// The template is parsed at most once; a prefix with no source is
    /// `PROMPT_TEMPLATE_NOT_FOUND` (divergence 3).
    pub fn apply(&self, file_prefix: &str, variables: &Value) -> Result<String, BaseError> {
        let template = self.load(file_prefix)?;
        // `template.format(variables).content` (`:100`).
        let formatted = template.format(Some(variables))?;
        formatted_text(&formatted, file_prefix)
    }

    /// `get_template` (`:118-131`) — the parsed template, without substituting
    /// anything.
    ///
    /// The handle is shared with the cache (divergence 5), so a second call for
    /// the same prefix answers the same object.
    pub fn get_template(&self, file_prefix: &str) -> Result<Arc<PromptTemplate>, BaseError> {
        self.load(file_prefix)
    }

    /// `clear_cache` (`:104-116`) — forget the parsed templates, all of them or
    /// one prefix.
    ///
    /// The sources are untouched, so every cleared template still resolves on
    /// the next call — it is just parsed again.
    pub fn clear_cache(&self, file_prefix: Option<&str>) {
        let mut cache = self.lock();
        match file_prefix {
            None => cache.clear(),
            Some(prefix) => {
                cache.remove(prefix);
            }
        }
    }

    /// `_load_prompt_template` (`:53-82`) — the cached template, parsed and
    /// cached on first use.
    fn load(&self, file_prefix: &str) -> Result<Arc<PromptTemplate>, BaseError> {
        // `if file_prefix in self._prompt_cache` (`:67-69`).
        if let Some(template) = self.lock().get(file_prefix) {
            return Ok(Arc::clone(template));
        }

        // `if not file_path.exists(): raise FileNotFoundError` (`:72-74`).
        let content = self
            .sources
            .get(file_prefix)
            .ok_or_else(|| not_found_error(file_prefix))?;
        // `PromptTemplate(content=content)` (`:77`).
        let template = Arc::new(PromptTemplate::new(content));

        // `self._prompt_cache[file_prefix] = template` (`:80`), then answer the
        // cached entry: a second thread that parsed the same prefix meanwhile
        // must not split the identity divergence 5 promises.
        let mut cache = self.lock();
        Ok(Arc::clone(
            cache.entry(file_prefix.to_string()).or_insert(template),
        ))
    }

    /// The cache guard, taken through a poison (the guarded map is a plain
    /// `BTreeMap`, so a panicking holder cannot have left it inconsistent).
    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Arc<PromptTemplate>>> {
        self.cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The text of a formatted template (divergence 7).
///
/// Every source this applier can hold is markdown text, so `format` always
/// answers [`PromptContent::Text`]; the helper still reports the other arm
/// rather than flattening a message list.
fn formatted_text(template: &PromptTemplate, file_prefix: &str) -> Result<String, BaseError> {
    match template.content() {
        PromptContent::Text(text) => Ok(text.clone()),
        PromptContent::Messages(_) => Err(build_error(
            StatusCode::PromptTemplateInvalid,
            format!("Prompt template is not text: {file_prefix}.md"),
        )),
    }
}

/// `FileNotFoundError(f"Prompt file not found: {file_path}")` (`:74`) — the
/// prefix rather than a path, since the port has no files (divergence 3).
fn not_found_error(file_prefix: &str) -> BaseError {
    build_error(
        StatusCode::PromptTemplateNotFound,
        format!("Prompt file not found: {file_prefix}.md"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::message::BaseMessage;
    use serde_json::json;

    /// An applier over one template the test controls — the port's form of the
    /// upstream tests' `Path.read_text` patch (divergence 2).
    fn applier(template: &str) -> PromptApplier {
        PromptApplier::with_templates([("test_template", template)])
    }

    /// Every `{{name}}` inside `text`, in order of appearance.
    fn placeholders(text: &str) -> Vec<String> {
        let mut names = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find("{{") {
            let after = &rest[start + 2..];
            let Some(end) = after.find("}}") else {
                break;
            };
            names.push(after[..end].to_string());
            rest = &after[end + 2..];
        }
        names
    }

    #[test]
    fn apply_substitutes_every_variable() {
        // `:98-100`; test_prompt_applier.py:39-53.
        let applier = applier("Hello {{name}}, welcome to {{place}}!");
        let result = applier
            .apply(
                "test_template",
                &json!({"name": "Alice", "place": "Wonderland"}),
            )
            .expect("apply");
        assert_eq!(result, "Hello Alice, welcome to Wonderland!");
    }

    #[test]
    fn apply_without_variables_answers_the_template() {
        // `:100` over a template with nothing to substitute;
        // test_prompt_applier.py:57-67.
        let applier = applier("Simple template without variables");
        assert_eq!(
            applier.apply("test_template", &json!({})).expect("apply"),
            "Simple template without variables"
        );
    }

    #[test]
    fn a_placeholder_without_a_value_keeps_its_literal() {
        // `template.py:65-66` + `assembler.py:109-115` (divergence 6) — the
        // object is not empty, so the template is formatted, but `name` is not
        // in it.
        let applier = applier("Hello {{name}}!");
        assert_eq!(
            applier
                .apply("test_template", &json!({"other": "x"}))
                .expect("apply"),
            "Hello {{name}}!"
        );
    }

    #[test]
    fn special_characters_survive_substitution() {
        // test_prompt_applier.py:203-216.
        let applier = applier("User input: {{user_input}}");
        let result = applier
            .apply(
                "test_template",
                &json!({"user_input": "Hello, world! How are you? @#$%^&*()"}),
            )
            .expect("apply");
        assert_eq!(result, "User input: Hello, world! How are you? @#$%^&*()");
    }

    #[test]
    fn a_template_is_parsed_once_then_shared_from_the_cache() {
        // `:67-69`; test_prompt_applier.py:144-158 (`template1 is template2`).
        let applier = applier("Cached template content");
        let first = applier.get_template("test_template").expect("first");
        let second = applier.get_template("test_template").expect("second");

        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(second.text(), Some("Cached template content"));
    }

    #[test]
    fn get_template_leaves_the_placeholders_alone() {
        // `:118-131` — only `apply` substitutes;
        // test_prompt_applier.py:129-140.
        let applier = applier("Hello {{name}}!");
        let template = applier.get_template("test_template").expect("template");

        assert_eq!(template.text(), Some("Hello {{name}}!"));
        assert_eq!(
            applier
                .apply("test_template", &json!({"name": "Alice"}))
                .expect("apply"),
            "Hello Alice!"
        );
    }

    #[test]
    fn clearing_one_prefix_parses_it_again_next_time() {
        // `:114-116` — the entry is dropped, the source is not.
        let applier = applier("Cached template content");
        let before = applier.get_template("test_template").expect("before");
        applier.clear_cache(Some("test_template"));
        let after = applier.get_template("test_template").expect("after");

        assert!(
            !Arc::ptr_eq(&before, &after),
            "a fresh parse, not the entry"
        );
        assert_eq!(after.text(), Some("Cached template content"));
    }

    #[test]
    fn clearing_everything_keeps_every_template_resolvable() {
        // `:111-113`; test_prompt_applier.py:102-125 (the re-read after the
        // clear).
        let applier = PromptApplier::with_templates([("one", "first"), ("two", "second")]);
        let one = applier.get_template("one").expect("one");
        let two = applier.get_template("two").expect("two");

        applier.clear_cache(None);

        let one_again = applier.get_template("one").expect("one again");
        let two_again = applier.get_template("two").expect("two again");
        assert!(!Arc::ptr_eq(&one, &one_again));
        assert!(!Arc::ptr_eq(&two, &two_again));
        assert_eq!(applier.apply("two", &json!({})).expect("apply"), "second");
    }

    #[test]
    fn an_unknown_prefix_is_not_found() {
        // `:72-74` — upstream raises `FileNotFoundError`, the port
        // `PROMPT_TEMPLATE_NOT_FOUND` (divergence 3);
        // test_prompt_applier.py:88-98, :160-170.
        let applier = applier("text");

        let err = applier
            .get_template("no_such_template")
            .map(|_| ())
            .expect_err("get_template");
        assert_eq!(err.code(), 180003);
        assert!(
            err.to_string()
                .contains("Prompt file not found: no_such_template.md")
        );

        let err = applier
            .apply("no_such_template", &json!({}))
            .expect_err("apply");
        assert_eq!(err.code(), 180003);
    }

    #[test]
    fn a_message_list_template_is_reported_as_invalid() {
        // Divergence 7 — the arm cannot be reached through `with_templates`
        // (every source is text), so the helper is exercised directly.
        let message: BaseMessage =
            serde_json::from_value(json!({"role": "user", "content": "hi"})).expect("message");
        let template = PromptTemplate::from_messages(vec![message]);

        let err = formatted_text(&template, "chat_template").expect_err("not text");
        assert_eq!(err.code(), 180004);
        assert!(err.to_string().contains("chat_template.md"));
    }

    #[test]
    fn the_shipped_table_names_the_prefixes_the_engine_asks_for() {
        // The four upstream call sites: `:38` of `long_term_memory_extractor`,
        // `:73` of `memory_analyzer`, `:304` of `generation`, `:174` of
        // `mem_update_checker`.
        let prefixes: Vec<&str> = ENGINE_TEMPLATES.iter().map(|entry| entry.0).collect();
        assert_eq!(
            prefixes,
            vec![
                "fragment_memory_prompt",
                "memory_analysis_prompt",
                "memory_update_check",
                "semantic_validation",
            ]
        );
    }

    #[test]
    fn every_shipped_template_substitutes_every_placeholder_it_has() {
        // The whole point of the embedded table (divergence 2): each shipped
        // template parses, and each `{{key}}` in it is a key `apply` can fill —
        // so a placeholder no call site supplies would show up here.
        let applier = PromptApplier::new();

        for (prefix, _) in ENGINE_TEMPLATES {
            let template = applier.get_template(prefix).expect("shipped template");
            let text = template.text().expect("a markdown source");

            let mut variables = serde_json::Map::new();
            for name in placeholders(text) {
                variables.insert(name.clone(), json!(format!("[{name}]")));
            }
            assert!(!variables.is_empty(), "{prefix} has no placeholders");

            let applied = applier
                .apply(prefix, &Value::Object(variables))
                .expect("apply");
            assert!(
                !applied.contains("{{"),
                "{prefix} left a placeholder behind: {applied}"
            );
        }
    }

    #[test]
    fn the_default_applier_is_the_engine_table() {
        // `PromptApplier()` (`:31`) — the construction the four call sites use.
        let applier = PromptApplier::default();
        let applied = applier
            .apply(
                "memory_update_check",
                &json!({"new_information": "n", "old_information": "o"}),
            )
            .expect("apply");

        assert!(!applied.contains("{{new_information}}"));
        assert!(!applied.contains("{{old_information}}"));
    }
}
