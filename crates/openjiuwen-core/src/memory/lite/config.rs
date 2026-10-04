//! `MemorySettings` — the port of `openjiuwen/core/memory/lite/config.py`.
//!
//! The `lite` engine's whole configuration surface. Upstream models it as one
//! dataclass whose members are untyped `Dict[str, Any]` blocks; the port pins
//! each block to a struct holding **exactly the keys the ported call sites
//! read** (surveyed across `manager.py`'s `settings.` reads; the `sync` keys
//! whose loss has a consequence are decided in plan §7.6), so a typo in a
//! settings path is a compile error rather than a silent fall-through to a
//! `.get()` default.
//!
//! # Divergences (documented)
//!
//! 1. **The `Dict[str, Any]` blocks are typed structs** (`chunking`, `query`,
//!    `store`, `sync`, `cache`). Keys beyond the ones the ported range reads are
//!    dropped rather than carried: upstream would keep them in the dict, but
//!    nothing in `lite/**` reads them, and the exclusion is visible here.
//! 2. **`create_memory_settings` is gone.** Its `**overrides` loop is
//!    `hasattr`/`setattr` reflection, which Rust has no analogue for; no call
//!    site in the ported range passes an override, and
//!    [`MemorySettings::default`] plus the public fields cover the same ground.
//!    (Upstream already documents its `workspace_dir` argument as unused.)
//! 3. **`query.keywordMinScore` is a real field.** `manager.py` reads it with a
//!    `0.1` default, but upstream's own defaults dict **omits** it — so the
//!    upstream default and the field's default only agree by accident. The port
//!    makes that value explicit (0.1) instead of relying on the reader's
//!    fallback.
//! 4. **The nested defaults are `const`s.** Upstream rebuilds each dict through
//!    a `field(default_factory=lambda: {...})`; the port writes the same numbers
//!    once in [`Default`], where the "value that ships" is greppable.
//! 5. **`is_memory_enabled` reads a non-UTF-8 value as the default.** Python
//!    compares the raw environment string; [`std::env::var`] fails on non-UTF-8,
//!    which the port treats as "unset" (i.e. enabled), matching the default.

use std::env;

/// Python `MemorySettings` (`config.py:17`).
#[derive(Clone, Debug, PartialEq)]
pub struct MemorySettings {
    /// `model` — the embedding model name.
    pub model: String,
    /// `sources` — the source directories to index.
    pub sources: Vec<String>,
    /// `extra_paths` — extra memory files/directories to index.
    pub extra_paths: Vec<String>,
    /// `chunking`.
    pub chunking: ChunkingSettings,
    /// `query`.
    pub query: QuerySettings,
    /// `store`.
    pub store: StoreSettings,
    /// `sync`.
    pub sync: SyncSettings,
    /// `cache`.
    pub cache: CacheSettings,
}

/// Python `settings.chunking` (`config.py:31`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkingSettings {
    /// `tokens`.
    pub tokens: i64,
    /// `overlap`.
    pub overlap: i64,
}

/// Python `settings.query` (`config.py:33`).
#[derive(Clone, Debug, PartialEq)]
pub struct QuerySettings {
    /// `max_results`.
    pub max_results: i64,
    /// `min_score`.
    pub min_score: f64,
    /// `keywordMinScore` — read by `manager.py` with a 0.1 default although
    /// upstream's defaults dict omits it (divergence 3).
    pub keyword_min_score: f64,
    /// `hybrid`.
    pub hybrid: HybridSettings,
}

/// Python `settings.query["hybrid"]` (`config.py:36`).
#[derive(Clone, Debug, PartialEq)]
pub struct HybridSettings {
    /// `enabled`.
    pub enabled: bool,
    /// `vectorWeight`.
    pub vector_weight: f64,
    /// `textWeight`.
    pub text_weight: f64,
    /// `candidateMultiplier`.
    pub candidate_multiplier: f64,
}

/// Python `settings.store` (`config.py:47`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreSettings {
    /// `path` — the sqlite file, relative to the memory directory.
    pub path: String,
    /// `vector`.
    pub vector: StoreToggle,
    /// `fts`.
    pub fts: StoreToggle,
}

/// Python `settings.store["vector"]` / `["fts"]` (`config.py:49`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoreToggle {
    /// `enabled`.
    pub enabled: bool,
}

/// Python `settings.sync` (`config.py:54`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncSettings {
    /// `watch`.
    pub watch: bool,
    /// `watchDebounceMs`.
    pub watch_debounce_ms: i64,
    /// `onSearch`.
    pub on_search: bool,
    /// `onSessionStart`.
    pub on_session_start: bool,
    /// `intervalMinutes` — `0` means "no periodic reindex".
    pub interval_minutes: i64,
}

/// Python `settings.cache` (`config.py:62`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheSettings {
    /// `enabled`.
    pub enabled: bool,
    /// `maxEntries`.
    pub max_entries: i64,
}

impl Default for MemorySettings {
    /// The dataclass's field defaults (`config.py:29-66`, divergence 4).
    fn default() -> Self {
        Self {
            model: "text-embedding-v3".to_string(),
            sources: vec!["memory".to_string(), "sessions".to_string()],
            extra_paths: Vec::new(),
            chunking: ChunkingSettings::default(),
            query: QuerySettings::default(),
            store: StoreSettings::default(),
            sync: SyncSettings::default(),
            cache: CacheSettings::default(),
        }
    }
}

impl Default for ChunkingSettings {
    /// `{"tokens": 256, "overlap": 32}`.
    fn default() -> Self {
        Self {
            tokens: 256,
            overlap: 32,
        }
    }
}

impl Default for QuerySettings {
    /// `{"max_results": 10, "min_score": 0.3, ...}` plus the reader-side
    /// `keywordMinScore` default (divergence 3).
    fn default() -> Self {
        Self {
            max_results: 10,
            min_score: 0.3,
            keyword_min_score: 0.1,
            hybrid: HybridSettings::default(),
        }
    }
}

impl Default for HybridSettings {
    /// `{"enabled": True, "vectorWeight": 0.7, "textWeight": 0.3,
    /// "candidateMultiplier": 2.0}`.
    fn default() -> Self {
        Self {
            enabled: true,
            vector_weight: 0.7,
            text_weight: 0.3,
            candidate_multiplier: 2.0,
        }
    }
}

impl Default for StoreSettings {
    /// `{"path": "memory.db", "vector": {"enabled": True}, "fts":
    /// {"enabled": True}}`.
    fn default() -> Self {
        Self {
            path: "memory.db".to_string(),
            vector: StoreToggle { enabled: true },
            fts: StoreToggle { enabled: true },
        }
    }
}

impl Default for SyncSettings {
    /// `{"watch": True, "watchDebounceMs": 2000, "onSearch": True,
    /// "onSessionStart": True, "intervalMinutes": 0}`.
    fn default() -> Self {
        Self {
            watch: true,
            watch_debounce_ms: 2000,
            on_search: true,
            on_session_start: true,
            interval_minutes: 0,
        }
    }
}

impl Default for CacheSettings {
    /// `{"enabled": True, "maxEntries": 10000}`.
    fn default() -> Self {
        Self {
            enabled: true,
            max_entries: 10000,
        }
    }
}

/// Python `is_memory_enabled` (`config.py:85`) — `MEMORY_ENABLED`, defaulting
/// to enabled, parsed case-insensitively (divergence 5).
pub fn is_memory_enabled() -> bool {
    parse_enabled(env::var("MEMORY_ENABLED").ok().as_deref())
}

/// The parse half of [`is_memory_enabled`], split out so the accepted spellings
/// are testable without touching the process environment.
///
/// `env_enabled = os.getenv("MEMORY_ENABLED", "true").lower()` then
/// `env_enabled in ("true", "1", "yes")` (`config.py:86-87`).
fn parse_enabled(value: Option<&str>) -> bool {
    matches!(
        value.unwrap_or("true").to_lowercase().as_str(),
        "true" | "1" | "yes"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    #[test]
    fn the_defaults_are_the_dataclasses() {
        // config.py:29-66.
        let settings = MemorySettings::default();
        assert_eq!(settings.model, "text-embedding-v3");
        assert_eq!(settings.sources, vec!["memory", "sessions"]);
        assert!(settings.extra_paths.is_empty());

        assert_eq!(settings.chunking.tokens, 256);
        assert_eq!(settings.chunking.overlap, 32);

        assert_eq!(settings.query.max_results, 10);
        assert_eq!(settings.query.min_score, 0.3);
        assert!(settings.query.hybrid.enabled);
        assert_eq!(settings.query.hybrid.vector_weight, 0.7);
        assert_eq!(settings.query.hybrid.text_weight, 0.3);
        assert_eq!(settings.query.hybrid.candidate_multiplier, 2.0);

        assert_eq!(settings.store.path, "memory.db");
        assert!(settings.store.vector.enabled);
        assert!(settings.store.fts.enabled);

        assert!(settings.sync.watch);
        assert_eq!(settings.sync.watch_debounce_ms, 2000);
        assert!(settings.sync.on_search);
        assert!(settings.sync.on_session_start);
        assert_eq!(settings.sync.interval_minutes, 0);

        assert!(settings.cache.enabled);
        assert_eq!(settings.cache.max_entries, 10000);
    }

    #[test]
    fn keyword_min_score_is_the_readers_default() {
        // Divergence 3 — `manager.py` reads `query.get("keywordMinScore",
        // 0.1)`; the field makes it explicit.
        assert_eq!(MemorySettings::default().query.keyword_min_score, 0.1);
    }

    #[test]
    fn the_enabled_spellings_match_pythons() {
        // config.py:86-87 — `("true", "1", "yes")`, case-insensitive, with
        // `true` for an unset variable.
        assert!(parse_enabled(None), "unset defaults to enabled");
        for value in ["true", "True", "TRUE", "1", "yes", "Yes", "YES"] {
            assert!(parse_enabled(Some(value)), "{value}");
        }
        for value in ["false", "0", "no", "", "on", "t"] {
            assert!(!parse_enabled(Some(value)), "{value}");
        }
    }

    #[test]
    #[serial]
    fn the_env_read_follows_memory_enabled() {
        // config.py:86 — `os.getenv("MEMORY_ENABLED", "true")`. Serial: the
        // process environment is shared by every test thread.
        let previous = env::var("MEMORY_ENABLED").ok();

        env::set_var("MEMORY_ENABLED", "0");
        assert!(!is_memory_enabled());
        env::set_var("MEMORY_ENABLED", "Yes");
        assert!(is_memory_enabled());
        env::remove_var("MEMORY_ENABLED");
        assert!(is_memory_enabled());

        if let Some(previous) = previous {
            env::set_var("MEMORY_ENABLED", previous);
        }
    }
}
