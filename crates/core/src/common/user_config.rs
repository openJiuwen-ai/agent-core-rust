//! User config — Rust port of `openjiuwen/core/common/security/user_config.py`
//! (v0.1.19, 108 lines).
//!
//! The process-global settings singleton behind the `sensitive_mode` switches
//! the LLM components read (`UserConfig.is_sensitive()`, llm_comp.py:176 etc.):
//! error messages carry the raw model output only when the process is *not* in
//! sensitive mode.
//!
//! | Python | Rust | Note |
//! |---|---|---|
//! | `UserConfig.is_sensitive` (user_config.py:46) | [`UserConfig::is_sensitive`] | eagerly `getboolean("settings", "is_sensitive")` |
//! | `is_sensitive()` classmethod (59-64) | [`is_sensitive`] free fn | `IS_SENSITIVE=false` (case-insensitive) wins; else the config value |
//! | `set_config_path` (51-56) | [`set_config_path`] | `COMMON_USER_CONFIG_PROCESS_ERROR` "config already initialized" |
//! | `get_config` (57-58) | [`get_config`] | `OnceLock<Arc<UserConfig>>` (double-checked lock → `get_or_init`) |
//! | `get_sensitive_paths` / `get_sensitive_paths_list` (66-68, 89-99) | [`UserConfig::get_sensitive_paths`] | lazy split-on-comma, strip, drop empties; copy on read |
//! | `set_is_sensitive` (70-75) | [`UserConfig::set_is_sensitive`] | `AtomicBool` (Python mutates under `_lock`) |
//! | `_resolve_and_check` (77-87) | `resolve_and_check` | `COMMON_USER_CONFIG_PROCESS_ERROR` "config file must inside root" |
//! | `configparser.ConfigParser` | `parse_ini` | **INI subset**, see divergences |
//!
//! # Divergences from Python (documented)
//!
//! - **The config-file reader is an INI subset.** `configparser` is not in the
//!   Rust dependency set and the whole file is only ever read for the two
//!   `[settings]` keys below, so `parse_ini` supports exactly what those keys
//!   need: `[section]` headers, `key = value` / `key : value`, `#`/`;`
//!   full-line comments, indented continuation lines, and option names
//!   lower-cased (configparser's default). Anything else — interpolation,
//!   `DEFAULT` sections (the *file-level* one; the built-in defaults are still
//!   applied), duplicated keys (configparser's `strict=True` raises) — is not
//!   reproduced. A malformed file falls back to the built-in defaults, same as
//!   Python's `except Exception: self._cfg.read_dict(self.DEFAULT)`
//!   (user_config.py:38-43).
//! - **Config errors are `BaseError`s.** Python lets `configparser.Error`
//!   (`NoSectionError` / `ValueError` from `getboolean`) escape `__init__`;
//!   Rust maps them to `COMMON_USER_CONFIG_PROCESS_ERROR` — the same status the
//!   class already uses for its own two failures (user_config.py:53, 84).
//! - **`resolve_and_check` is lexical.** Python's `Path.resolve()` is
//!   `strict=False`: it absolutises and folds `.`/`..` without touching the
//!   filesystem. Rust's `canonicalize()` requires the path to exist, so the port
//!   folds the components lexically (and, unlike Python, a `..` that escapes the
//!   root is still caught by the same `starts_with` check).
//! - **`expandvars` covers `$NAME` / `${NAME}`.** Python's
//!   `os.path.expandvars` also covers `%NAME%` on Windows; the Rust port keeps
//!   the POSIX forms (the crate targets the same Linux/Android hosts as the
//!   rest of the port).

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::common::exception::{build_error, BaseError, StatusCode};

/// Python `DEFAULT_SENSITIVE_PATH_STR` (user_config.py:17-18).
pub const DEFAULT_SENSITIVE_PATH_STR: &str =
    "/etc/passwd,/etc/shadow,/etc/hosts,/etc/hostname,/etc/ssh/,\
C:\\Windows\\System32\\,C:\\Windows\\SysWOW64\\,C:\\Windows\\System\\";

/// Python `DEFAULT_SENSITIVE_PATHS` (user_config.py:19-20).
pub const DEFAULT_SENSITIVE_PATHS: &[&str] = &[
    "/etc/passwd",
    "/etc/shadow",
    "/etc/hosts",
    "/etc/hostname",
    "/etc/ssh/",
    "C:\\Windows\\System32\\",
    "C:\\Windows\\SysWOW64\\",
    "C:\\Windows\\System\\",
];

/// The `[settings]` section name (user_config.py:30).
const SETTINGS_SECTION: &str = "settings";
/// The `is_sensitive` key (user_config.py:31).
const IS_SENSITIVE_KEY: &str = "is_sensitive";
/// The `sensitive_paths` key (user_config.py:32).
const SENSITIVE_PATHS_KEY: &str = "sensitive_paths";
/// The env var that overrides both the file and the default (user_config.py:60).
const IS_SENSITIVE_ENV: &str = "IS_SENSITIVE";

/// Python `UserConfig` (user_config.py:24).
pub struct UserConfig {
    /// `self.is_sensitive` (user_config.py:46) — mutated by
    /// [`UserConfig::set_is_sensitive`].
    is_sensitive: AtomicBool,
    /// The parsed `[settings]` section (`self._cfg`, user_config.py:37-43).
    settings: HashMap<String, String>,
    /// `self._sensitive_paths` cache (user_config.py:47).
    sensitive_paths: Mutex<Option<Vec<String>>>,
}

impl UserConfig {
    /// `UserConfig()` — the built-in defaults (user_config.py:29-34): the LLM
    /// components' path when no config file was registered. Cannot fail (no
    /// file is read; the default `is_sensitive` is the literal `true`).
    pub fn new() -> Self {
        Self {
            is_sensitive: AtomicBool::new(true),
            settings: default_settings(),
            sensitive_paths: Mutex::new(None),
        }
    }

    /// `UserConfig.__init__` (user_config.py:36-46): read `config_path` when it
    /// is a file (falling back to the defaults on any read error), else the
    /// defaults.
    pub fn from_path(config_path: Option<&Path>) -> Result<Self, BaseError> {
        let mut settings: HashMap<String, String> = default_settings();

        if let Some(path) = config_path {
            if path.is_file() {
                match std::fs::read_to_string(path) {
                    Ok(text) => match parse_ini(&text) {
                        Ok(parsed) => {
                            if let Some(section) = parsed.get(SETTINGS_SECTION) {
                                for (key, value) in section {
                                    settings.insert(key.clone(), value.clone());
                                }
                            }
                        }
                        // `except Exception: self._cfg.read_dict(self.DEFAULT)`
                        // (user_config.py:40-41) — malformed file → defaults.
                        Err(_) => {}
                    },
                    Err(_) => {}
                }
            }
        }

        // `self.is_sensitive = self._cfg.getboolean("settings", "is_sensitive")`
        // (user_config.py:46) — a missing/invalid value raises upstream.
        let raw = settings.get(IS_SENSITIVE_KEY).cloned().unwrap_or_default();
        let is_sensitive = getboolean(&raw).ok_or_else(|| {
            build_error(
                StatusCode::CommonUserConfigProcessError,
                format!("invalid is_sensitive value: '{raw}'"),
            )
        })?;

        Ok(Self {
            is_sensitive: AtomicBool::new(is_sensitive),
            settings,
            sensitive_paths: Mutex::new(None),
        })
    }

    /// `self.is_sensitive` (user_config.py:46) — the **already resolved** flag,
    /// without the env override (use [`is_sensitive`] for the classmethod).
    pub fn is_sensitive_flag(&self) -> bool {
        self.is_sensitive.load(Ordering::SeqCst)
    }

    /// `set_is_sensitive` (user_config.py:70-75).
    pub fn set_is_sensitive(&self, is_sensitive: bool) {
        self.is_sensitive.store(is_sensitive, Ordering::SeqCst);
    }

    /// `get_sensitive_paths` (user_config.py:66-68) — a fresh copy of the list.
    pub fn get_sensitive_paths(&self) -> Vec<String> {
        let mut cache = self
            .sensitive_paths
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if cache.is_none() {
            // `self._cfg.get("settings", "sensitive_paths", fallback="")`,
            // split on `,`, strip, drop empties; empty → the default list
            // (user_config.py:90-99).
            let raw = self
                .settings
                .get(SENSITIVE_PATHS_KEY)
                .cloned()
                .unwrap_or_default();
            let parsed: Vec<String> = raw
                .split(',')
                .map(|item| item.trim().to_string())
                .filter(|item| !item.is_empty())
                .collect();
            let resolved = if parsed.is_empty() {
                DEFAULT_SENSITIVE_PATHS
                    .iter()
                    .map(|item| item.to_string())
                    .collect()
            } else {
                parsed
            };
            *cache = Some(resolved);
        }
        cache.as_ref().map(|list| list.clone()).unwrap_or_default()
    }
}

impl Default for UserConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// The `DEFAULT` dict's `[settings]` section (user_config.py:29-32).
fn default_settings() -> HashMap<String, String> {
    let mut settings = HashMap::new();
    settings.insert(IS_SENSITIVE_KEY.to_string(), "true".to_string());
    settings.insert(
        SENSITIVE_PATHS_KEY.to_string(),
        DEFAULT_SENSITIVE_PATH_STR.to_string(),
    );
    settings
}

/// `cls._user_path` — set once by [`set_config_path`] (user_config.py:52-54).
static CONFIG_PATH: Mutex<Option<PathBuf>> = Mutex::new(None);
/// `cls._instance` (user_config.py:57-58).
static INSTANCE: OnceLock<Arc<UserConfig>> = OnceLock::new();

/// `UserConfig.set_config_path` (user_config.py:51-56).
pub fn set_config_path(path: &Path) -> Result<(), BaseError> {
    if INSTANCE.get().is_some() {
        return Err(build_error(
            StatusCode::CommonUserConfigProcessError,
            "config already initialized",
        ));
    }
    let resolved = resolve_and_check(path)?;
    let mut slot = CONFIG_PATH.lock().unwrap_or_else(|e| e.into_inner());
    *slot = Some(resolved);
    Ok(())
}

/// `UserConfig.get_config` (user_config.py:57-58) — the double-checked lock
/// becomes "return the installed instance, else build one and install it"
/// (`OnceLock::set` keeps whichever thread won, matching Python's `_lock`).
///
/// A construction failure (an unreadable `is_sensitive` in the config file)
/// propagates, exactly as Python's `__init__` raises out of `get_config`.
pub fn get_config() -> Result<Arc<UserConfig>, BaseError> {
    if let Some(instance) = INSTANCE.get() {
        return Ok(instance.clone());
    }
    let path = CONFIG_PATH
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let config = Arc::new(UserConfig::from_path(path.as_deref())?);
    let _ = INSTANCE.set(config.clone());
    Ok(INSTANCE.get().cloned().unwrap_or(config))
}

/// `UserConfig.is_sensitive` (user_config.py:59-64): `IS_SENSITIVE=false`
/// (case-insensitive) forces non-sensitive; otherwise the config value
/// (default `true`).
pub fn is_sensitive() -> bool {
    let env = std::env::var(IS_SENSITIVE_ENV).unwrap_or_else(|_| "true".to_string());
    if env.to_lowercase() == "false" {
        return false;
    }
    match get_config() {
        Ok(config) => config.is_sensitive_flag(),
        // `get_config()` raising is an exception upstream
        // (`UserConfig.get_config()` is called unconditionally here); the
        // Rust port degrades to the config default instead of panicking.
        Err(_) => true,
    }
}

/// `get_sensitive_paths` classmethod (user_config.py:66-68).
pub fn get_sensitive_paths() -> Vec<String> {
    match get_config() {
        Ok(config) => config.get_sensitive_paths(),
        Err(_) => DEFAULT_SENSITIVE_PATHS
            .iter()
            .map(|item| item.to_string())
            .collect(),
    }
}

/// `set_is_sensitive` classmethod (user_config.py:70-75).
pub fn set_is_sensitive(is_sensitive: bool) {
    if let Ok(config) = get_config() {
        config.set_is_sensitive(is_sensitive);
    }
}

/// `UserConfig._resolve_and_check` (user_config.py:77-87): expand `~` and
/// `$VAR`, absolutise, fold `.`/`..` lexically, then require the result to sit
/// inside the current working directory.
fn resolve_and_check(path: &Path) -> Result<PathBuf, BaseError> {
    let expanded = expandvars(&expanduser(path.to_string_lossy().as_ref()));
    let candidate = PathBuf::from(expanded);
    let absolute = if candidate.is_absolute() {
        candidate
    } else {
        std::env::current_dir()
            .map_err(|e| {
                build_error(
                    StatusCode::CommonUserConfigProcessError,
                    format!("failed to resolve config path: {e}"),
                )
            })?
            .join(candidate)
    };
    let resolved = normalize(&absolute);

    let root = std::env::current_dir().map_err(|e| {
        build_error(
            StatusCode::CommonUserConfigProcessError,
            format!("failed to resolve config path: {e}"),
        )
    })?;
    if !resolved.starts_with(normalize(&root)) {
        return Err(build_error(
            StatusCode::CommonUserConfigProcessError,
            "config file must inside root",
        ));
    }
    Ok(resolved)
}

/// `os.path.expanduser` — the `~` / `~/…` forms.
fn expanduser(path: &str) -> String {
    if !path.starts_with('~') {
        return path.to_string();
    }
    let home = std::env::var("HOME").unwrap_or_default();
    if path == "~" {
        return home;
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return format!("{home}/{rest}");
    }
    // `~user/...` — no passwd lookup in the port (documented on the module).
    path.to_string()
}

/// `os.path.expandvars` — `$NAME` and `${NAME}`.
fn expandvars(path: &str) -> String {
    let chars: Vec<char> = path.chars().collect();
    let mut out = String::with_capacity(path.len());
    let mut index = 0usize;
    while index < chars.len() {
        if chars[index] != '$' {
            out.push(chars[index]);
            index += 1;
            continue;
        }
        if index + 1 < chars.len() && chars[index + 1] == '{' {
            if let Some(close) = chars[index + 2..].iter().position(|c| *c == '}') {
                let name: String = chars[index + 2..index + 2 + close].iter().collect();
                match std::env::var(&name) {
                    Ok(value) => out.push_str(&value),
                    Err(_) => {
                        out.push_str(&chars[index..index + 3 + close].iter().collect::<String>())
                    }
                }
                index += 3 + close;
                continue;
            }
        }
        let start = index + 1;
        let mut end = start;
        while end < chars.len() && (chars[end].is_alphanumeric() || chars[end] == '_') {
            end += 1;
        }
        if end == start {
            out.push('$');
            index += 1;
            continue;
        }
        let name: String = chars[start..end].iter().collect();
        match std::env::var(&name) {
            Ok(value) => out.push_str(&value),
            Err(_) => out.push_str(&chars[index..end].iter().collect::<String>()),
        }
        index = end;
    }
    out
}

/// Fold `.` / `..` without touching the filesystem (`Path.resolve(strict=
/// False)`'s lexical half).
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// `configparser.ConfigParser.getboolean` for the values configparser accepts
/// (`1/yes/true/on` and `0/no/false/off`, case-insensitive).
fn getboolean(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "yes" | "true" | "on" => Some(true),
        "0" | "no" | "false" | "off" => Some(false),
        _ => None,
    }
}

/// The configparser subset the two `[settings]` keys need (module divergences):
/// section headers, `key = value` / `key : value`, full-line `#`/`;` comments
/// and indented continuation lines; option names lower-cased.
fn parse_ini(text: &str) -> Result<HashMap<String, HashMap<String, String>>, String> {
    let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut current: Option<String> = None;
    let mut last_key: Option<String> = None;

    for raw_line in text.lines() {
        let line = raw_line.trim_end();
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let name = trimmed[1..trimmed.len() - 1].trim().to_string();
            sections.entry(name.clone()).or_default();
            current = Some(name);
            last_key = None;
            continue;
        }
        // Indented continuation of the previous value.
        if line.starts_with(' ') || line.starts_with('\t') {
            let section = current.as_ref().ok_or("missing section header")?;
            if let Some(key) = &last_key {
                let entry = sections
                    .get_mut(section)
                    .ok_or("missing section header")?
                    .get_mut(key)
                    .ok_or("missing option")?;
                entry.push('\n');
                entry.push_str(trimmed);
            }
            continue;
        }

        let section = current.as_ref().ok_or("missing section header")?;
        let (key, value) = match trimmed.split_once('=').or_else(|| trimmed.split_once(':')) {
            Some((key, value)) => (key.trim().to_ascii_lowercase(), value.trim().to_string()),
            // A bare key with no delimiter is configparser's `allow_no_value`
            // (off by default) → parse error.
            None => return Err("source contains parsing errors".to_string()),
        };
        sections
            .get_mut(section)
            .ok_or("missing section header")?
            .insert(key.clone(), value);
        last_key = Some(key);
    }

    Ok(sections)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;
    use std::io::Write;

    /// `IS_SENSITIVE=false` forces non-sensitive regardless of the config
    /// (user_config.py:60-62).
    #[test]
    #[serial]
    fn env_false_wins() {
        std::env::set_var(IS_SENSITIVE_ENV, "FALSE");
        assert!(!is_sensitive());
        std::env::set_var(IS_SENSITIVE_ENV, "false");
        assert!(!is_sensitive());
        std::env::remove_var(IS_SENSITIVE_ENV);
        // Default config → sensitive.
        assert!(is_sensitive());
    }

    #[test]
    #[serial]
    fn env_true_does_not_force() {
        std::env::set_var(IS_SENSITIVE_ENV, "true");
        assert!(is_sensitive());
        std::env::remove_var(IS_SENSITIVE_ENV);
    }

    #[test]
    fn default_config_is_sensitive_with_the_default_paths() {
        let config = UserConfig::new();
        assert!(config.is_sensitive_flag());
        assert_eq!(
            config.get_sensitive_paths(),
            DEFAULT_SENSITIVE_PATHS
                .iter()
                .map(|item| item.to_string())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn config_file_overrides_the_defaults() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("jiuwen-user-config-{}.ini", uuid_like()));
        let mut file = std::fs::File::create(&path).expect("create");
        writeln!(
            file,
            "[settings]\nis_sensitive = False\nsensitive_paths = /a, /b ,, /c\n"
        )
        .expect("write");
        drop(file);

        let config = UserConfig::from_path(Some(&path)).expect("config");
        assert!(!config.is_sensitive_flag());
        assert_eq!(
            config.get_sensitive_paths(),
            vec!["/a".to_string(), "/b".to_string(), "/c".to_string()]
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn empty_sensitive_paths_falls_back_to_the_default_list() {
        let dir = std::env::temp_dir();
        let path = dir.join(format!("jiuwen-user-config-empty-{}.ini", uuid_like()));
        let mut file = std::fs::File::create(&path).expect("create");
        writeln!(file, "[settings]\nsensitive_paths =\n").expect("write");
        drop(file);

        let config = UserConfig::from_path(Some(&path)).expect("config");
        assert_eq!(
            config.get_sensitive_paths(),
            DEFAULT_SENSITIVE_PATHS
                .iter()
                .map(|item| item.to_string())
                .collect::<Vec<_>>()
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn getboolean_accepts_configparsers_spellings() {
        for value in ["1", "yes", "True", "ON"] {
            assert_eq!(getboolean(value), Some(true), "{value}");
        }
        for value in ["0", "no", "False", "off"] {
            assert_eq!(getboolean(value), Some(false), "{value}");
        }
        assert_eq!(getboolean("maybe"), None);
    }

    #[test]
    fn set_is_sensitive_mutates_the_flag_without_the_env_override() {
        let config = UserConfig::new();
        config.set_is_sensitive(false);
        assert!(!config.is_sensitive_flag());
        config.set_is_sensitive(true);
        assert!(config.is_sensitive_flag());
    }

    #[test]
    fn resolve_and_check_rejects_paths_outside_the_root() {
        let error = resolve_and_check(Path::new("/etc/passwd")).unwrap_err();
        assert_eq!(
            error.code(),
            StatusCode::CommonUserConfigProcessError.code()
        );
        assert!(error.message().contains("config file must inside root"));
    }

    #[test]
    fn resolve_and_check_expands_and_normalizes_an_inside_path() {
        // `./sub/../file` folds to `<cwd>/file`, which is inside the root.
        let resolved = resolve_and_check(Path::new("./sub/../openjiuwen.toml")).expect("resolved");
        let cwd = std::env::current_dir().expect("cwd");
        assert_eq!(resolved, cwd.join("openjiuwen.toml"));
    }

    #[test]
    fn expandvars_handles_both_posix_forms() {
        std::env::set_var("JIUWEN_TEST_VAR", "abc");
        assert_eq!(expandvars("$JIUWEN_TEST_VAR/x"), "abc/x");
        assert_eq!(expandvars("${JIUWEN_TEST_VAR}/x"), "abc/x");
        // Unknown names stay verbatim.
        assert_eq!(expandvars("$NOPE_XYZ/x"), "$NOPE_XYZ/x");
        std::env::remove_var("JIUWEN_TEST_VAR");
    }

    #[test]
    fn parse_ini_reads_sections_and_continuations() {
        let parsed = parse_ini("[settings]\n# c\nis_sensitive = True\npaths: /a,/b\n  /c\n")
            .expect("parsed");
        let settings = parsed.get("settings").expect("settings");
        assert_eq!(settings.get("is_sensitive"), Some(&"True".to_string()));
        assert_eq!(settings.get("paths"), Some(&"/a,/b\n/c".to_string()));
    }

    #[test]
    fn parse_ini_rejects_a_key_before_any_section() {
        assert!(parse_ini("is_sensitive = True\n").is_err());
    }

    fn uuid_like() -> String {
        use std::time::{SystemTime, UNIX_EPOCH};
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        format!("{nanos}")
    }
}
