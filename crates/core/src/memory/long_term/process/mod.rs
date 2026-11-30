//! `openjiuwen/core/memory/process/` — the extraction stage of the write path.
//!
//! The engine hands a batch of messages to [`extract::generation::Generator`],
//! which asks the model for the memories worth keeping and answers the units
//! the index managers then store (`long_term_memory.py:637`). The port keeps
//! upstream's nesting (plan §4):
//!
//! | upstream | here | stage |
//! |---|---|---|
//! | `extract/` | [`extract`] | Y11 |
//! | `refine/` | — | empty upstream (`__init__.py` 0 lines) |
//!
//! `refine/` is an empty package — its `__init__.py` holds nothing and no
//! module imports from it — so the port has no counterpart for it at all.

pub mod extract;
