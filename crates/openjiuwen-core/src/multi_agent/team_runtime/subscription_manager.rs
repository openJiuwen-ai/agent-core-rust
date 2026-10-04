//! Topic-to-agent subscription registry with wildcard matching.
//!
//! Mirrors Python `openjiuwen.core.multi_agent.team_runtime.subscription_manager`.
//! The registry keeps the same **pair** of indices (pattern -> agents and
//! agent -> patterns) so both lookup and removal stay cheap, and both sides are
//! pruned as soon as they go empty - that pruning is what makes
//! `list_subscriptions()` and `get_subscription_count()` report live state.
//!
//! # Wildcard matching
//!
//! `_match_pattern` is ported literally: an exact string comparison first, and
//! only a pattern that actually contains `*` or `?` falls through to the
//! [`fnmatch`] port below (方案 §7 项 10 - the matcher is hand-written because
//! the `glob` crate family gives `*` the wrong meaning: CPython's `fnmatch`
//! `*` crosses `/` and newlines, since `translate` wraps the regex in `(?s:…)`).
//!
//! Divergences from CPython, both deliberate:
//!
//! - **Case.** `fnmatch` folds case through `os.path.normcase`, which is the
//!   identity on POSIX and lowercases on Windows. The port is always
//!   case-sensitive (POSIX behaviour), so it does not depend on the host OS.
//! - **Character classes.** `[seq]` / `[!seq]` / `[a-z]` are supported. CPython's
//!   newer `translate` does extra surgery on pathological bodies (`[a-b-c]`);
//!   here a `-` is a range separator when it has a character on both sides and
//!   a literal otherwise, and an unclosed `[` is a literal `[` exactly as
//!   CPython's fallback does.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

/// Bidirectional topic subscription index (Python `SubscriptionManager`).
#[derive(Debug, Default)]
pub struct SubscriptionManager {
    /// Topic pattern -> subscribed agent ids.
    subscriptions: HashMap<String, HashSet<String>>,
    /// Agent id -> subscribed topic patterns.
    agent_topics: HashMap<String, HashSet<String>>,
}

impl SubscriptionManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Subscribe `agent_id` to `topic_pattern` (idempotent, Python
    /// `subscribe`).
    pub fn subscribe(&mut self, agent_id: &str, topic_pattern: &str) {
        self.subscriptions
            .entry(topic_pattern.to_string())
            .or_default()
            .insert(agent_id.to_string());
        self.agent_topics
            .entry(agent_id.to_string())
            .or_default()
            .insert(topic_pattern.to_string());
        log::debug!("[SubscriptionManager] {agent_id} subscribed to {topic_pattern}");
    }

    /// Drop one subscription, pruning both indices (Python `unsubscribe`).
    pub fn unsubscribe(&mut self, agent_id: &str, topic_pattern: &str) {
        if let Some(agents) = self.subscriptions.get_mut(topic_pattern) {
            agents.remove(agent_id);
            if agents.is_empty() {
                self.subscriptions.remove(topic_pattern);
            }
        }
        if let Some(patterns) = self.agent_topics.get_mut(agent_id) {
            patterns.remove(topic_pattern);
            if patterns.is_empty() {
                self.agent_topics.remove(agent_id);
            }
        }
        log::debug!("[SubscriptionManager] {agent_id} unsubscribed from {topic_pattern}");
    }

    /// Drop every subscription of one agent (Python `unsubscribe_all`).
    pub fn unsubscribe_all(&mut self, agent_id: &str) {
        let Some(patterns) = self.agent_topics.remove(agent_id) else {
            return;
        };
        for topic in patterns {
            if let Some(agents) = self.subscriptions.get_mut(&topic) {
                agents.remove(agent_id);
                if agents.is_empty() {
                    self.subscriptions.remove(&topic);
                }
            }
        }
        log::debug!("[SubscriptionManager] Removed all subscriptions for {agent_id}");
    }

    /// All agents whose pattern matches `topic_id` (Python `get_subscribers`).
    ///
    /// Order is unspecified (Python returns `list(set)`); callers that care
    /// sort.
    pub fn get_subscribers(&self, topic_id: &str) -> Vec<String> {
        let mut subscribers: HashSet<String> = HashSet::new();
        for (pattern, agents) in &self.subscriptions {
            if Self::match_pattern(topic_id, pattern) {
                subscribers.extend(agents.iter().cloned());
            }
        }
        log::debug!(
            "[SubscriptionManager] Found {} subscribers for: {topic_id}",
            subscribers.len()
        );
        subscribers.into_iter().collect()
    }

    /// Python `_match_pattern`: exact hit, or `fnmatch` when the pattern
    /// carries a wildcard.
    fn match_pattern(topic_id: &str, pattern: &str) -> bool {
        if pattern == topic_id {
            return true;
        }
        if pattern.contains('*') || pattern.contains('?') {
            return fnmatch(topic_id, pattern);
        }
        false
    }

    /// Total number of live subscriptions (Python `get_subscription_count`).
    pub fn get_subscription_count(&self) -> usize {
        self.subscriptions.values().map(HashSet::len).sum()
    }

    /// Debug view of the registry (Python `list_subscriptions`).
    ///
    /// `Some(agent_id)` yields `{"agent_id": …, "topics": […]}`; `None` yields
    /// `{"subscriptions": {pattern: [agent, …]}}`. Python tests truthiness
    /// (`if agent_id:`), so an empty `agent_id` also takes the full view -
    /// mirrored by the `filter` below. Lists are sorted here where Python's are
    /// set-ordered, so the output is deterministic.
    pub fn list_subscriptions(&self, agent_id: Option<&str>) -> Value {
        match agent_id.filter(|id| !id.is_empty()) {
            Some(agent_id) => {
                let mut topics: Vec<String> = self
                    .agent_topics
                    .get(agent_id)
                    .map(|patterns| patterns.iter().cloned().collect())
                    .unwrap_or_default();
                topics.sort();
                json!({"agent_id": agent_id, "topics": topics})
            }
            None => {
                let subscriptions: Map<String, Value> = self
                    .subscriptions
                    .iter()
                    .map(|(pattern, agents)| {
                        let mut agents: Vec<String> = agents.iter().cloned().collect();
                        agents.sort();
                        (pattern.clone(), Value::from(agents))
                    })
                    .collect();
                json!({"subscriptions": subscriptions})
            }
        }
    }
}

/// One element of a `fnmatch` pattern.
#[derive(Debug, Clone, PartialEq)]
enum Element {
    /// `*` - any sequence, the empty one included; `/` and newlines are **not**
    /// special (CPython wraps its translated regex in `(?s:…)`).
    Star,
    /// `?` - exactly one character.
    AnyChar,
    /// `[seq]` / `[!seq]` - one character from a class.
    Class(CharClass),
    /// Anything else matches itself.
    Literal(char),
}

/// A parsed `[...]` character class.
#[derive(Debug, Clone, PartialEq)]
struct CharClass {
    /// `[!seq]`.
    negated: bool,
    /// Members in pattern order.
    items: Vec<ClassItem>,
}

/// One member of a [`CharClass`].
#[derive(Debug, Clone, PartialEq)]
enum ClassItem {
    /// A single character.
    Char(char),
    /// `a-z`, inclusive at both ends (code point order).
    Range(char, char),
}

impl CharClass {
    fn contains(&self, c: char) -> bool {
        let hit = self.items.iter().any(|item| match item {
            ClassItem::Char(x) => *x == c,
            ClassItem::Range(low, high) => (*low..=*high).contains(&c),
        });
        hit != self.negated
    }
}

/// CPython `fnmatch.fnmatch` for the `*` / `?` / `[seq]` subset.
///
/// Greedy match with backtracking to the most recent `*`, so there is no
/// recursion depth to worry about.
fn fnmatch(name: &str, pattern: &str) -> bool {
    let elements = parse_pattern(pattern);
    let name: Vec<char> = name.chars().collect();
    let mut ni = 0usize;
    let mut ei = 0usize;
    // (element index just past the star, name index the star has eaten so far)
    let mut backtrack: Option<(usize, usize)> = None;

    while ni < name.len() {
        match elements.get(ei) {
            Some(Element::Star) => {
                backtrack = Some((ei + 1, ni));
                ei += 1;
                continue;
            }
            Some(element) if element_matches(element, name[ni]) => {
                ei += 1;
                ni += 1;
                continue;
            }
            _ => {}
        }
        // Mismatch (or pattern exhausted): let the last `*` swallow one more
        // character and retry from there.
        match backtrack {
            Some((star_ei, star_ni)) => {
                ei = star_ei;
                ni = star_ni + 1;
                backtrack = Some((star_ei, star_ni + 1));
            }
            None => return false,
        }
    }

    // The name is consumed; only trailing `*`s may remain.
    elements[ei..]
        .iter()
        .all(|element| matches!(element, Element::Star))
}

fn element_matches(element: &Element, c: char) -> bool {
    match element {
        // Handled by the loop before this is consulted.
        Element::Star => false,
        Element::AnyChar => true,
        Element::Class(class) => class.contains(c),
        Element::Literal(expected) => *expected == c,
    }
}

/// Split a pattern into [`Element`]s.
fn parse_pattern(pattern: &str) -> Vec<Element> {
    let chars: Vec<char> = pattern.chars().collect();
    let mut elements = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '*' => {
                elements.push(Element::Star);
                i += 1;
            }
            '?' => {
                elements.push(Element::AnyChar);
                i += 1;
            }
            '[' => match parse_class(&chars, i) {
                // Unclosed `[`: CPython's translate emits a literal `\[` and
                // keeps scanning from just after the bracket.
                None => {
                    elements.push(Element::Literal('['));
                    i += 1;
                }
                Some((class, next)) => {
                    elements.push(Element::Class(class));
                    i = next;
                }
            },
            c => {
                elements.push(Element::Literal(c));
                i += 1;
            }
        }
    }
    elements
}

/// Parse the class whose `[` sits at `open`.
///
/// Returns the class plus the index just past its closing `]`, or `None` when
/// the bracket never closes. A `]` directly after `[` (or `[!`) is a member,
/// not the closer - same scan as CPython's `translate`.
fn parse_class(chars: &[char], open: usize) -> Option<(CharClass, usize)> {
    let mut i = open + 1;
    let negated = chars.get(i) == Some(&'!');
    if negated {
        i += 1;
    }
    let mut body: Vec<char> = Vec::new();
    if chars.get(i) == Some(&']') {
        body.push(']');
        i += 1;
    }
    while i < chars.len() && chars[i] != ']' {
        body.push(chars[i]);
        i += 1;
    }
    if i >= chars.len() {
        return None;
    }
    let class = CharClass {
        negated,
        items: parse_class_items(&body),
    };
    Some((class, i + 1))
}

/// Turn a class body into members: `-` is a range separator only when a
/// character sits on both sides, otherwise it is a literal.
fn parse_class_items(body: &[char]) -> Vec<ClassItem> {
    let mut items = Vec::new();
    let mut i = 0;
    while i < body.len() {
        if i + 2 < body.len() && body[i + 1] == '-' {
            items.push(ClassItem::Range(body[i], body[i + 2]));
            i += 3;
        } else {
            items.push(ClassItem::Char(body[i]));
            i += 1;
        }
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The subscribers of one topic, sorted so assertions are stable (the
    /// manager returns them in `HashSet` order, like Python's `list(set)`).
    fn subscribers(manager: &SubscriptionManager, topic_id: &str) -> Vec<String> {
        let mut agents = manager.get_subscribers(topic_id);
        agents.sort();
        agents
    }

    fn has_subscriber(manager: &SubscriptionManager, topic_id: &str, agent_id: &str) -> bool {
        manager
            .get_subscribers(topic_id)
            .iter()
            .any(|id| id == agent_id)
    }

    // ------------------------------------------------------------------
    // subscribe / unsubscribe
    // ------------------------------------------------------------------

    /// Python `test_subscribe_registers_agent_to_topic`.
    #[test]
    fn subscribe_registers_agent_to_topic() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "code_events");
        assert!(has_subscriber(&manager, "code_events", "agent_a"));
    }

    /// Python `test_subscribe_multiple_agents_to_same_topic`.
    #[test]
    fn subscribe_multiple_agents_to_same_topic() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "events");
        manager.subscribe("agent_b", "events");
        assert_eq!(subscribers(&manager, "events"), ["agent_a", "agent_b"]);
    }

    /// Python `test_subscribe_same_agent_to_multiple_topics`.
    #[test]
    fn subscribe_same_agent_to_multiple_topics() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "topic1");
        manager.subscribe("agent_a", "topic2");
        assert!(has_subscriber(&manager, "topic1", "agent_a"));
        assert!(has_subscriber(&manager, "topic2", "agent_a"));
    }

    /// Python `test_subscribe_idempotent_for_same_agent_topic`.
    #[test]
    fn subscribe_idempotent_for_same_agent_topic() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "events");
        manager.subscribe("agent_a", "events");
        assert_eq!(subscribers(&manager, "events"), ["agent_a"]);
    }

    /// Python `test_unsubscribe_removes_agent_from_topic`.
    #[test]
    fn unsubscribe_removes_agent_from_topic() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "events");
        manager.unsubscribe("agent_a", "events");
        assert!(!has_subscriber(&manager, "events", "agent_a"));
    }

    /// Python `test_unsubscribe_cleans_empty_topic_entry`.
    #[test]
    fn unsubscribe_cleans_empty_topic_entry() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "events");
        manager.unsubscribe("agent_a", "events");
        let listed = manager.list_subscriptions(None);
        assert!(listed["subscriptions"].get("events").is_none());
    }

    /// Python `test_unsubscribe_nonexistent_agent_is_safe`.
    #[test]
    fn unsubscribe_nonexistent_agent_is_safe() {
        let mut manager = SubscriptionManager::new();
        manager.unsubscribe("ghost_agent", "no_topic");
        assert_eq!(manager.get_subscription_count(), 0);
    }

    /// Python `test_unsubscribe_all_removes_all_subscriptions`.
    #[test]
    fn unsubscribe_all_removes_all_subscriptions() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "topic1");
        manager.subscribe("agent_a", "topic2");
        manager.unsubscribe_all("agent_a");
        assert!(!has_subscriber(&manager, "topic1", "agent_a"));
        assert!(!has_subscriber(&manager, "topic2", "agent_a"));
    }

    /// Python `test_unsubscribe_all_leaves_other_agents_intact`.
    #[test]
    fn unsubscribe_all_leaves_other_agents_intact() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "events");
        manager.subscribe("agent_b", "events");
        manager.unsubscribe_all("agent_a");
        assert_eq!(subscribers(&manager, "events"), ["agent_b"]);
    }

    /// Python `test_unsubscribe_all_nonexistent_agent_is_safe`.
    #[test]
    fn unsubscribe_all_nonexistent_agent_is_safe() {
        let mut manager = SubscriptionManager::new();
        manager.unsubscribe_all("ghost");
        assert_eq!(manager.get_subscription_count(), 0);
    }

    // ------------------------------------------------------------------
    // get_subscribers / wildcard matching
    // ------------------------------------------------------------------

    /// Python `test_get_subscribers_exact_match`.
    #[test]
    fn get_subscribers_exact_match() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "code_events");
        assert_eq!(subscribers(&manager, "code_events"), ["agent_a"]);
    }

    /// Python `test_get_subscribers_no_match_returns_empty`.
    #[test]
    fn get_subscribers_no_match_returns_empty() {
        let manager = SubscriptionManager::new();
        assert!(subscribers(&manager, "unknown_topic").is_empty());
    }

    /// Python `test_wildcard_star_matches_any_sequence`.
    #[test]
    fn wildcard_star_matches_any_sequence() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "code_*");
        for topic in ["code_events", "code_review", "code_"] {
            assert!(has_subscriber(&manager, topic, "agent_a"), "{topic}");
        }
    }

    /// Python `test_wildcard_star_does_not_match_different_prefix`.
    #[test]
    fn wildcard_star_does_not_match_different_prefix() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "code_*");
        assert!(!has_subscriber(&manager, "data_events", "agent_a"));
    }

    /// Python `test_wildcard_question_mark_matches_single_char`.
    #[test]
    fn wildcard_question_mark_matches_single_char() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "event_?");
        assert!(has_subscriber(&manager, "event_A", "agent_a"));
        assert!(has_subscriber(&manager, "event_1", "agent_a"));
        // Two characters after the prefix: no match.
        assert!(!has_subscriber(&manager, "event_AB", "agent_a"));
    }

    /// Python `test_global_wildcard_matches_all`.
    #[test]
    fn global_wildcard_matches_all() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "*");
        assert!(has_subscriber(&manager, "anything", "agent_a"));
        assert!(has_subscriber(&manager, "code_events", "agent_a"));
    }

    /// Python `test_multiple_patterns_fan_out`.
    #[test]
    fn multiple_patterns_fan_out() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "*");
        manager.subscribe("agent_b", "code_*");
        manager.subscribe("agent_c", "code_events");
        assert_eq!(
            subscribers(&manager, "code_events"),
            ["agent_a", "agent_b", "agent_c"]
        );
    }

    // ------------------------------------------------------------------
    // get_subscription_count / list_subscriptions
    // ------------------------------------------------------------------

    /// Python `test_get_subscription_count_empty`.
    #[test]
    fn get_subscription_count_empty() {
        assert_eq!(SubscriptionManager::new().get_subscription_count(), 0);
    }

    /// Python `test_get_subscription_count_increments`.
    #[test]
    fn get_subscription_count_increments() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "t1");
        manager.subscribe("agent_b", "t1");
        manager.subscribe("agent_a", "t2");
        assert_eq!(manager.get_subscription_count(), 3);
    }

    /// Python `test_get_subscription_count_decrements_on_unsubscribe`.
    #[test]
    fn get_subscription_count_decrements_on_unsubscribe() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "t1");
        manager.subscribe("agent_a", "t2");
        manager.unsubscribe("agent_a", "t1");
        assert_eq!(manager.get_subscription_count(), 1);
    }

    /// Python `test_list_subscriptions_all`.
    #[test]
    fn list_subscriptions_all() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "t1");
        manager.subscribe("agent_b", "t2");
        let listed = manager.list_subscriptions(None);
        assert_eq!(listed["subscriptions"]["t1"], json!(["agent_a"]));
        assert_eq!(listed["subscriptions"]["t2"], json!(["agent_b"]));
    }

    /// Python `test_list_subscriptions_filtered_by_agent`.
    #[test]
    fn list_subscriptions_filtered_by_agent() {
        let mut manager = SubscriptionManager::new();
        manager.subscribe("agent_a", "t1");
        manager.subscribe("agent_a", "t2");
        manager.subscribe("agent_b", "t3");
        let listed = manager.list_subscriptions(Some("agent_a"));
        assert_eq!(listed["agent_id"], "agent_a");
        assert_eq!(listed["topics"], json!(["t1", "t2"]));
    }

    /// Python `test_list_subscriptions_for_unknown_agent`.
    #[test]
    fn list_subscriptions_for_unknown_agent() {
        let manager = SubscriptionManager::new();
        let listed = manager.list_subscriptions(Some("unknown"));
        assert_eq!(listed["agent_id"], "unknown");
        assert_eq!(listed["topics"], json!([]));
    }

    // ------------------------------------------------------------------
    // fnmatch port (Rust-only: the Python cases above reach the matcher only
    // through `*` and `?`, these pin the rest of the ported semantics)
    // ------------------------------------------------------------------

    /// Why the matcher is hand-written instead of delegated to a glob crate:
    /// `*` and `?` also cross `/` and newlines (CPython translates to
    /// `(?s:…)` and gives `/` no special meaning).
    #[test]
    fn fnmatch_wildcards_cross_slashes_and_newlines() {
        assert!(fnmatch("a/b", "a*"));
        assert!(fnmatch("a/b", "*"));
        assert!(fnmatch("a\nb", "a*b"));
        assert!(fnmatch("a\n", "a?"));
    }

    /// `[seq]` / `[a-z]` / `[!seq]`, including the `]`-first and unclosed
    /// bracket cases CPython's `translate` scans for.
    #[test]
    fn fnmatch_supports_character_classes() {
        assert!(fnmatch("b", "[a-c]"));
        assert!(!fnmatch("d", "[a-c]"));
        assert!(fnmatch("5", "[0-9]"));
        assert!(!fnmatch("b", "[!a-c]"));
        assert!(fnmatch("x", "[!a-c]"));
        assert!(fnmatch("]", "[]]"));
        assert!(fnmatch("x", "[!]]"));
        // An unclosed bracket is a literal.
        assert!(fnmatch("[", "[[]"));
        assert!(fnmatch("a[b", "a[b*"));
        assert!(!fnmatch("b", "a[b*"));
    }

    /// A `-` with a character on both sides is a range; anywhere else it is a
    /// literal (`[a-]` is CPython's `[a\-]`).
    #[test]
    fn fnmatch_hyphen_is_literal_without_neighbours() {
        assert!(fnmatch("a", "[a-]"));
        assert!(fnmatch("-", "[a-]"));
        assert!(fnmatch("-", "[-a]"));
        assert!(!fnmatch("b", "[a-]"));
    }

    /// POSIX `normcase` is the identity, so matching is case-sensitive here
    /// (documented divergence: Python folds case on Windows).
    #[test]
    fn fnmatch_is_case_sensitive() {
        assert!(!fnmatch("Code_Events", "code_*"));
        assert!(fnmatch("Code_Events", "Code_*"));
    }
}
