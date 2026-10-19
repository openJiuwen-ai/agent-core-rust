//! **G's engine body** — the port of
//! `openjiuwen/core/memory/graph/graph_memory/`.
//!
//! `GraphMemory` is the graph engine: it turns an episode into entities,
//! relations and a merged graph, and searches the graph back. Upstream splits
//! the work across six modules plus a dead `local_storage/` package; the port
//! mirrors each in a file of the same name.
//!
//! # Layout
//!
//! | port | upstream | lines |
//! |---|---|---|
//! | [`parse_llm_response`] | `parse_llm_response.py` | 283 |
//! | [`states`] | `states.py` | 338 |
//! | [`postprocess_graph_objects`] | `postprocess_graph_objects.py` | 190 |
//! | [`utils`] | `utils.py` | 86 |
//! | [`validate_input`] | `validate_input.py` | 82 |
//! | `base` | `base.py` | 1134 (Y20) |
//!
//! `local_storage/` is **not ported** (§3.2, align-table row `noport`): it holds
//! one constant, `DEFAULT_GRAPH_STORAGE_DIR = os.path.dirname(__file__)`, and
//! nothing in the whole tree reads it. Its `makedirs` call lives in
//! `GraphConfig.check_validity` (`config.py:47-73`), which the port drops
//! alongside the backend factory (face 10, divergence 7).
//!
//! # Status
//!
//! Y19 lands the five support modules above — the parse helpers, the state
//! dataclasses, the post-processing passes and the two validators — together
//! with the injected store (face 10, [`super::memory_graph_store`]) and its
//! double ([`super::testing`]) that they are all written against. Y20 adds
//! [`base`] and Y21 the main-path cases.
//!
//! Nothing here is re-exported by [`crate::memory`]: the engine has no
//! production consumer (the module header of [`super`] explains why), so its
//! surface stays module-local.

pub mod base;
pub mod parse_llm_response;
pub mod postprocess_graph_objects;
pub mod states;
pub mod utils;
pub mod validate_input;
