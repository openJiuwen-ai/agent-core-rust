//! **Idle-aware background scheduling** — the port of
//! `openjiuwen/core/memory/dreaming/`.
//!
//! Upstream's `dreaming/` package holds a single class,
//! [`DreamingOrchestrator`]: a periodic loop that runs a caller-supplied sweep
//! when the agent is idle. It is the "X 适配层" half of the batch's §4.2 split
//! (857 lines across `external/` + `dreaming/`), and it has no consumer in this
//! crate — the module exists so the engine's own callers can drive it with a
//! handle they own (§5.2 去全局).
//!
//! # Layout
//!
//! | port | upstream | lines |
//! |---|---|---|
//! | [`orchestrator`] | `orchestrator.py` | 98 |
//!
//! `dreaming/__init__.py` only re-exported the class; that re-export is folded
//! into this `mod.rs`.
//!
//! Nothing here is re-exported by [`crate::memory`]. See the module header of
//! [`orchestrator`] for the divergences from upstream.

// —— 2026-10-11（C12 门面收窄）：组内子模块降 `pub(crate)`，沿用下方既有的平铺清单。 ——
pub(crate) mod orchestrator;

pub use orchestrator::{
    BusyChecker, DreamingHealth, DreamingOrchestrator, SweepFn, DEFAULT_NAME,
    INITIAL_DELAY_SECONDS, MIN_INTERVAL_SECONDS,
};
