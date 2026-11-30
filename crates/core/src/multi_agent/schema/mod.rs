//! Team schema types — the identity cards an agent team is addressed by.
//!
//! Mirrors Python `openjiuwen.core.multi_agent.schema` (`schema/team_card.py`
//! holds the two card types; the Python package `__init__.py` is empty, so
//! Rust's `schema` module is the direct counterpart).

pub mod team_card;

pub use team_card::{EventDrivenTeamCard, TeamCard};
