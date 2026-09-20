//! Agent contracts and single-agent implementations.
//!
//! Both Single and Duplex agents depend on [`api`]. Concrete Single Agent
//! implementations live in [`single`]; Duplex remains a peer module.

pub mod api;
pub mod single;
