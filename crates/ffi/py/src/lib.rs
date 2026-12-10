#![allow(non_local_definitions)]

//! PyO3 bindings for openjiuwen-core (`crates/ffi/py`).
//!
//! This crate is the Python-facing FFI layer planned in the API comparison:
//! it exposes Rust-core capabilities that the Python package
//! `openjiuwen.core` offers as module-level functions. Complex values cross
//! the boundary as JSON strings, matching the existing JNI/NAPI style.

use pyo3::prelude::*;

mod a2a;
mod common;
mod context;
mod graph;
mod memory;
mod model;
mod multi_agent;
mod react;
mod runner;
mod runtime;
mod session;
mod skills;
mod store;
mod sysop;
mod tool;
mod util;
mod workflow;

#[pyfunction]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[pymodule]
fn _rust(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(version, m)?)?;
    a2a::register(m)?;
    common::register(m)?;
    context::register(m)?;
    graph::register(m)?;
    memory::register(m)?;
    model::register(m)?;
    multi_agent::register(m)?;
    react::register(m)?;
    runner::register(m)?;
    session::register(m)?;
    skills::register(m)?;
    store::register(m)?;
    sysop::register(m)?;
    tool::register(m)?;
    workflow::register(m)?;
    Ok(())
}
