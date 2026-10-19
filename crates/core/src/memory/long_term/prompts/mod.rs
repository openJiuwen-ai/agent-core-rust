//! The long-term memory engine's prompt assets
//! (`openjiuwen/core/memory/prompts/`).
//!
//! One module, as upstream: [`prompt_applier`] — the loader and formatter every
//! LLM call in the engine goes through. The directory also holds the four
//! markdown templates themselves (266 lines): they are data rather than code,
//! and the port embeds them with `include_str!` from
//! [`prompt_applier::PromptApplier::new`] instead of reading them at runtime.

pub mod prompt_applier;
