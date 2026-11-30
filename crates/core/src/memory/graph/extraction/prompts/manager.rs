//! The prompt template manager — the port of
//! `openjiuwen/core/memory/graph/extraction/prompts/manager.py`.
//!
//! Loads the `.pr.md` files once each, splits them into their role-tagged
//! messages ([`PromptManager::load_pr_content`]), and hands a template back by
//! name ([`PromptManager::get`]). Every extraction assembler takes its
//! template from here (`extraction_prompts.py`'s ten `TemplateManager().get`
//! calls).
//!
//! A `.pr.md` file is a sequence of `` `#role#` `` delimited fragments:
//!
//! ```text
//! `#system#`You are an expert …
//! `#user#`# Context{{source_description}}
//! ```
//!
//! # Divergences (documented)
//!
//! 1. **No singleton (D6, §5.2).** Upstream is
//!    `ThreadSafePromptManager` with a `__new__` that answers one instance per
//!    process (`manager.py:24-35`), reached as `TemplateManager()` from ten
//!    call sites. The port is a plain struct the caller holds and passes —
//!    the treatment `PromptApplier` gets (`prompt_applier.rs`, divergence 1).
//!    The `thread_lock` RLock, `_initialized` and `__slots__` go with it: the
//!    [`Mutex`] over the table is the thread safety, and [`PromptManager::new`]
//!    runs once because it is called once.
//! 2. **The templates are embedded, not globbed.** `prompt_root_dir` globs
//!    `**/*.pr.md` relative to the module (`:42-44`), groups the hits by
//!    directory (`:43-45`) and reads each file (`:106-107`). The port embeds
//!    the same 22 files as [`CN_PROMPTS`] / [`EN_PROMPTS`] — two
//!    `include_str!` tables in the directory-grouped shape the upstream loop
//!    registers them in. Nothing touches the filesystem, so a deployment
//!    cannot lose a prompt and no path can reach outside the package (the
//!    treatment `PromptApplier` gets).
//! 3. **`register_in_bulk` takes the table, not a directory.**
//!    `register_in_bulk(prompt_dir, name="")` (`:79-100`) globs
//!    `<prompt_dir>/*.pr.md` and reports `MEMORY_GRAPH_PROMPT_FILES_MISSING`
//!    when it finds none (`:92-96`). With the files gone (divergence 2) the
//!    directory has no meaning; the port takes the templates themselves and
//!    keeps the error for the empty table, which is upstream's "no `.pr.md`
//!    found" case exactly. The name is upstream's `name` — the log line's
//!    group label (`cn`, `en`), defaulted to the directory's basename at
//!    `:98-99`.
//! 4. **The template name drops the `.pr.md` suffix** (`:105`) — the same key
//!    every caller passes: `entity_extraction_<operation>_<language>`.
//! 5. **`load_pr_content` answers [`BaseMessage`]s.** Upstream answers
//!    `list[dict[str, str]]` with `role` / `content` keys (`:54-72`), which
//!    `PromptTemplate`'s pydantic coercion turns into message objects
//!    (`:109`); the port builds the messages directly. The split is the same
//!    one Python's `re.split` with a capture group makes, empty fragments
//!    included (they are skipped at `:61-62`).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use regex::Regex;

use crate::common::exception::{BaseError, StatusCode, StatusCodeTemplate};
use crate::models::message::BaseMessage;
use crate::models::prompt::PromptTemplate;

/// `PR_PATTERN` (`manager.py:21`) — a backticked `#role#`, one of the four.
const PR_PATTERN: &str = r"(?s)`#((?:user)|(?:system)|(?:assistant)|(?:tool))#`";

/// The four names the delimiter may carry (`manager.py:56`).
const ROLES: [&str; 4] = ["user", "system", "assistant", "tool"];

// ---- the shipped prompts (prompts/cn/*.pr.md, prompts/en/*.pr.md) ----

/// The Chinese prompts, embedded at compile time (divergence 2), in file-name
/// order.
///
/// `entity_extraction_check_missing_cn` is shipped and registered but named by
/// no call: no operation `check_missing` exists (`extraction_prompts.py`
/// builds ten names, of which one is this one's near neighbour `json`).
static CN_PROMPTS: [(&str, &str); 11] = [
    (
        "entity_extraction_check_missing_cn",
        include_str!("cn/entity_extraction_check_missing_cn.pr.md"),
    ),
    (
        "entity_extraction_conversation_cn",
        include_str!("cn/entity_extraction_conversation_cn.pr.md"),
    ),
    (
        "entity_extraction_dedupe_entity_cn",
        include_str!("cn/entity_extraction_dedupe_entity_cn.pr.md"),
    ),
    (
        "entity_extraction_dedupe_relation_cn",
        include_str!("cn/entity_extraction_dedupe_relation_cn.pr.md"),
    ),
    (
        "entity_extraction_document_cn",
        include_str!("cn/entity_extraction_document_cn.pr.md"),
    ),
    (
        "entity_extraction_entity_merge_cn",
        include_str!("cn/entity_extraction_entity_merge_cn.pr.md"),
    ),
    (
        "entity_extraction_json_cn",
        include_str!("cn/entity_extraction_json_cn.pr.md"),
    ),
    (
        "entity_extraction_relation_cn",
        include_str!("cn/entity_extraction_relation_cn.pr.md"),
    ),
    (
        "entity_extraction_relation_filter_cn",
        include_str!("cn/entity_extraction_relation_filter_cn.pr.md"),
    ),
    (
        "entity_extraction_summary_create_cn",
        include_str!("cn/entity_extraction_summary_create_cn.pr.md"),
    ),
    (
        "entity_extraction_timezone_cn",
        include_str!("cn/entity_extraction_timezone_cn.pr.md"),
    ),
];

/// The English prompts, embedded at compile time (divergence 2), in file-name
/// order.
static EN_PROMPTS: [(&str, &str); 11] = [
    (
        "entity_extraction_check_missing_en",
        include_str!("en/entity_extraction_check_missing_en.pr.md"),
    ),
    (
        "entity_extraction_conversation_en",
        include_str!("en/entity_extraction_conversation_en.pr.md"),
    ),
    (
        "entity_extraction_dedupe_entity_en",
        include_str!("en/entity_extraction_dedupe_entity_en.pr.md"),
    ),
    (
        "entity_extraction_dedupe_relation_en",
        include_str!("en/entity_extraction_dedupe_relation_en.pr.md"),
    ),
    (
        "entity_extraction_document_en",
        include_str!("en/entity_extraction_document_en.pr.md"),
    ),
    (
        "entity_extraction_entity_merge_en",
        include_str!("en/entity_extraction_entity_merge_en.pr.md"),
    ),
    (
        "entity_extraction_json_en",
        include_str!("en/entity_extraction_json_en.pr.md"),
    ),
    (
        "entity_extraction_relation_en",
        include_str!("en/entity_extraction_relation_en.pr.md"),
    ),
    (
        "entity_extraction_relation_filter_en",
        include_str!("en/entity_extraction_relation_filter_en.pr.md"),
    ),
    (
        "entity_extraction_summary_create_en",
        include_str!("en/entity_extraction_summary_create_en.pr.md"),
    ),
    (
        "entity_extraction_timezone_en",
        include_str!("en/entity_extraction_timezone_en.pr.md"),
    ),
];

/// The two language directories, in the order upstream's `set` iteration
/// registers them (`manager.py:43-47`).
static PROMPT_GROUPS: [(&str, &[(&str, &str)]); 2] = [("cn", &CN_PROMPTS), ("en", &EN_PROMPTS)];

// ---- PromptManager (manager.py:24) ----

/// Python `ThreadSafePromptManager` (`manager.py:24`), the name
/// `prompts/__init__.py:10` re-exports as `TemplateManager`.
pub struct PromptManager {
    /// The registered templates by name — upstream's `_mgr` repository
    /// (`:41`) and `_all_prompt_names` set (`:40`), which are one map here
    /// because [`contains`](PromptManager::contains) asks the same question
    /// [`get`](PromptManager::get) does.
    prompts: Mutex<BTreeMap<String, Arc<PromptTemplate>>>,
}

impl Default for PromptManager {
    fn default() -> Self {
        Self::new()
    }
}

impl PromptManager {
    /// `ThreadSafePromptManager()` (`manager.py:37-48`) over the two embedded
    /// language directories.
    pub fn new() -> Self {
        let manager = Self {
            prompts: Mutex::new(BTreeMap::new()),
        };
        for (name, templates) in PROMPT_GROUPS.iter().copied() {
            manager
                .register_in_bulk(name, templates)
                .expect("the shipped prompt tables are not empty");
        }
        manager
    }

    /// `__contains__` (`manager.py:50-51`) — whether a template is registered
    /// under `name`.
    pub fn contains(&self, name: &str) -> bool {
        self.prompts().contains_key(name)
    }

    /// `get` (`manager.py:74-77`) — the template registered under `name`, or
    /// `None`.
    ///
    /// Upstream waits on the class RLock and asks `PromptMgr.get_prompt`,
    /// which answers `None` for a name nobody registered
    /// (`prompt_manager.py:32-35`). The handle is shared, as upstream's cached
    /// object is — see `PromptApplier`'s divergence 5.
    pub fn get(&self, name: &str) -> Option<Arc<PromptTemplate>> {
        self.prompts().get(name).map(Arc::clone)
    }

    /// The registered names, in name order.
    pub fn names(&self) -> Vec<String> {
        self.prompts().keys().cloned().collect()
    }

    /// `register_in_bulk` (`manager.py:79-100`) over an in-memory table
    /// (divergence 3).
    ///
    /// An empty table is upstream's "no `.pr.md` files found in
    /// `prompt_dir`" (`:92-96`) and reports
    /// [`StatusCode::MemoryGraphPromptFilesMissing`]; otherwise each
    /// `(name, content)` pair is registered under the name it carries —
    /// upstream's `t_name`, the file name minus `.pr.md` (`:105`) — and the
    /// count is logged against `name` (`:100`).
    pub fn register_in_bulk(
        &self,
        name: &str,
        templates: &[(&str, &str)],
    ) -> Result<(), BaseError> {
        if templates.is_empty() {
            // `build_error(…, prompt_dir=prompt_dir)` (`:93-96`) renders the
            // status's own message against the parameter.
            return Err(
                StatusCodeTemplate::new(StatusCode::MemoryGraphPromptFilesMissing)
                    .with("prompt_dir", serde_json::Value::from(name))
                    .build(""),
            );
        }
        let mut prompts = self.prompts();
        for (template_name, content) in templates {
            let messages = Self::load_pr_content(content);
            prompts.insert(
                template_name.to_string(),
                Arc::new(PromptTemplate::from_messages(messages).with_name(template_name)),
            );
        }
        log::info!(
            "[memory] Graph Memory: loaded {} prompts from {}",
            templates.len(),
            name
        );
        Ok(())
    }

    /// `load_pr_content` (`manager.py:53-72`) — the template's messages.
    ///
    /// The content is split on the role delimiters; a fragment that is exactly
    /// a role name opens a message and the next fragment becomes its content,
    /// backticks-free. Everything else — the text before the first delimiter,
    /// a fragment that is not a role, an empty fragment — is dropped, as
    /// upstream's state machine drops it.
    pub fn load_pr_content(content: &str) -> Vec<BaseMessage> {
        let mut messages = Vec::new();
        let mut role: Option<&str> = None;
        let mut last = 0;
        for captures in pattern().captures_iter(content) {
            let whole = captures.get(0).expect("the whole match");
            let delimiter_role = captures.get(1).expect("the role group").as_str();
            Self::handle_fragment(&content[last..whole.start()], &mut role, &mut messages);
            Self::handle_fragment(delimiter_role, &mut role, &mut messages);
            last = whole.end();
        }
        Self::handle_fragment(&content[last..], &mut role, &mut messages);
        messages
    }

    /// One fragment of [`load_pr_content`](PromptManager::load_pr_content)
    /// (`manager.py:60-71`).
    fn handle_fragment<'a>(
        fragment: &'a str,
        role: &mut Option<&'a str>,
        messages: &mut Vec<BaseMessage>,
    ) {
        if fragment.is_empty() {
            return;
        }
        match *role {
            Some(current) => {
                messages.push(message(current, fragment));
                *role = None;
            }
            None => {
                if ROLES.contains(&fragment) {
                    *role = Some(fragment);
                }
            }
        }
    }

    /// The table guard, taken through a poison (the guarded map is a plain
    /// `BTreeMap`, so a panicking holder cannot have left it inconsistent).
    fn prompts(&self) -> MutexGuard<'_, BTreeMap<String, Arc<PromptTemplate>>> {
        self.prompts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// `PR_PATTERN`'s compiled form (`manager.py:21`).
fn pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(PR_PATTERN).expect("a literal pattern"))
}

/// `dict(role=line, content=line)` (`manager.py:65,68`).
fn message(role: &str, content: &str) -> BaseMessage {
    BaseMessage {
        role: role.to_string(),
        content: serde_json::Value::String(content.to_string()),
        name: None,
        tool_call_id: None,
        tool_calls: None,
        reasoning_content: None,
        metadata: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(template: &PromptTemplate) -> Vec<(String, String)> {
        template
            .to_messages()
            .into_iter()
            .map(|message| {
                let content = message.content_str();
                (message.role, content)
            })
            .collect()
    }

    #[test]
    fn a_template_splits_into_its_role_tagged_messages() {
        // manager.py:53-72 — `#system#`…`#user#`….
        let messages =
            PromptManager::load_pr_content("`#system#`You are an expert.\n`#user#`# Context");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, "system");
        assert_eq!(messages[0].content_str(), "You are an expert.\n");
        assert_eq!(messages[1].role, "user");
        assert_eq!(messages[1].content_str(), "# Context");
    }

    #[test]
    fn a_fragment_keeps_the_newlines_around_it() {
        // The content fragment is everything between two delimiters
        // (manager.py:68), leading and trailing newline included.
        let messages =
            PromptManager::load_pr_content("`#system#`\nline one\nline two\n`#user#`\ntail");
        assert_eq!(messages[0].content_str(), "\nline one\nline two\n");
        assert_eq!(messages[1].content_str(), "\ntail");
    }

    #[test]
    fn a_fragment_before_the_first_delimiter_is_dropped() {
        // manager.py:63-66 — the state machine is waiting for a role, and
        // "preamble" is not one.
        let messages = PromptManager::load_pr_content("preamble`#user#`hello");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].content_str(), "hello");
    }

    #[test]
    fn every_role_the_pattern_names_is_recognized() {
        // manager.py:21,56 — user, system, assistant, tool.
        for role in ROLES {
            let content = format!("`#{role}#`body");
            let messages = PromptManager::load_pr_content(&content);
            assert_eq!(messages.len(), 1, "{role}");
            assert_eq!(messages[0].role, role);
        }
    }

    #[test]
    fn an_unknown_role_is_not_a_delimiter() {
        // The pattern only matches the four names.
        let messages = PromptManager::load_pr_content("`#developer#`body");
        assert!(messages.is_empty());
    }

    #[test]
    fn the_manager_registers_both_languages() {
        // manager.py:42-48 — 22 templates, 11 per directory.
        let manager = PromptManager::new();
        assert_eq!(manager.names().len(), 22);
        assert!(manager.contains("entity_extraction_timezone_cn"));
        assert!(manager.contains("entity_extraction_timezone_en"));
        assert!(!manager.contains("entity_extraction_timezone"));
    }

    #[test]
    fn a_registered_template_carries_its_name_and_messages() {
        // manager.py:102-110 — `PromptTemplate(name=t_name, content=…)`.
        let manager = PromptManager::new();
        let template = manager
            .get("entity_extraction_timezone_en")
            .expect("registered");
        assert_eq!(template.name, "entity_extraction_timezone_en");
        assert_eq!(template.to_messages().len(), 2);

        let messages = texts(&template);
        assert_eq!(messages[0].0, "system");
        assert!(messages[0]
            .1
            .starts_with("You are an expert in predicting possible timezones"));
        assert_eq!(messages[1].0, "user");
        // The body keeps its `{{placeholder}}`s untouched.
        assert!(messages[1].1.contains("{{source_description}}"));
        assert!(messages[1].1.contains("{{extra_message}}"));
    }

    #[test]
    fn an_unregistered_name_answers_none() {
        // manager.py:74-77, via `PromptMgr.get_prompt` (prompt_manager.py:32).
        let manager = PromptManager::new();
        assert!(manager.get("entity_extraction_nope_cn").is_none());
    }

    #[test]
    fn registering_no_templates_reports_the_missing_files_error() {
        // manager.py:92-96 — the `MEMORY_GRAPH_PROMPT_FILES_MISSING` path.
        let manager = PromptManager::new();
        let error = manager
            .register_in_bulk("xx", &[])
            .expect_err("an empty table is an error");
        assert_eq!(error.code(), 158204);
        assert!(
            error
                .to_string()
                .contains("MEMORY_GRAPH_PROMPT_FILES_MISSING"),
            "{error}"
        );
        // The status renders its own message against `prompt_dir`.
        assert!(
            error
                .to_string()
                .contains("prompt files not found in directory xx"),
            "{error}"
        );
    }

    #[test]
    fn registering_a_template_makes_it_available() {
        // manager.py:102-110.
        let manager = PromptManager::new();
        manager
            .register_in_bulk("xx", &[("a_template", "`#user#`hello")])
            .expect("registers");
        let template = manager.get("a_template").expect("registered");
        assert_eq!(
            texts(&template),
            [("user".to_string(), "hello".to_string())]
        );
    }
}
