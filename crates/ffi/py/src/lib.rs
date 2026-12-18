#![allow(non_local_definitions)]

//! PyO3 bindings for openjiuwen-core (`crates/ffi/py`).
//!
//! This crate is the Python-facing FFI layer planned in the API comparison:
//! it exposes Rust-core capabilities that the Python package
//! `openjiuwen.core` offers as module-level functions. Complex values cross
//! the boundary as JSON strings, matching the existing JNI/NAPI style.

use pyo3::prelude::*;

mod a2a;
mod agent;
mod bridge;
mod common;
mod context;
mod errors;
mod graph;
mod memory;
mod model;
mod model_bridge;
mod multi_agent;
mod rail_bridge;
mod react;
mod runner;
mod runtime;
mod session;
mod skills;
mod store;
mod sysop;
mod tool;
mod tool_bridge;
mod util;
mod workflow;

#[pyfunction]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[pymodule]
fn _rust(m: &Bound<'_, PyModule>) -> PyResult<()> {
    // Rust 侧日志是**选择加入**的：库导入不应该往 stderr 打日志横幅，也不应该默认
    // 开 debug（core 的 `init()` 用 `filter_or("RUST_LOG", "debug")`）。设了
    // `RUST_LOG` 或调用 `openjiuwen_py.common.LogManager.initialize()` 才安装后端。
    if std::env::var_os("RUST_LOG").is_some() {
        openjiuwen_core::common::logging::init();
    }
    m.add_function(wrap_pyfunction!(version, m)?)?;
    a2a::register(m)?;
    agent::register(m)?;
    bridge::register(m)?;
    common::register(m)?;
    context::register(m)?;
    errors::register(m)?;
    graph::register(m)?;
    memory::register(m)?;
    model::register(m)?;
    model_bridge::register(m)?;
    multi_agent::register(m)?;
    rail_bridge::register(m)?;
    react::register(m)?;
    runner::register(m)?;
    session::register(m)?;
    skills::register(m)?;
    store::register(m)?;
    sysop::register(m)?;
    tool::register(m)?;
    tool_bridge::register(m)?;
    workflow::register(m)?;
    Ok(())
}
