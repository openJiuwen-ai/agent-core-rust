//! `checkpointerConfig.type` — the names a host may write must resolve.
//!
//! `redis` / `redis_checkpointer_cluster` are alias names for the same store
//! type as `persistence` (Java's static init registers them together), and the
//! Java demo — jiuwen-bbp's included — configures `{"type": "redis"}`. They
//! used to fail with "No checkpointer provider registered for type: …" and
//! silently fall back to a process-only checkpointer, because `Runner::start`
//! filled the provider registry by poking the map directly and so never ran
//! `CheckpointerFactory::register`'s alias branch.

use std::collections::HashMap;

use openjiuwen_core::{
    common::exception::BaseError,
    runner::Runner,
    store::checkpoint::{CheckpointerFactory, SharedCheckpointer},
};
use serde_json::{json, Value};

fn conf(pairs: &[(&str, Value)]) -> HashMap<String, Value> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

/// `unwrap_err` needs the ok type to be `Debug`, and `dyn Checkpointer` isn't.
fn expect_err(result: Result<SharedCheckpointer, BaseError>) -> BaseError {
    match result {
        Ok(_) => panic!("expected the checkpointer factory to reject this config"),
        Err(e) => e,
    }
}

#[test]
fn every_documented_type_name_resolves_after_runner_start() {
    Runner::start();
    for type_ in [
        "in_memory",
        "persistence",
        "redis",
        "redis_checkpointer_cluster",
    ] {
        assert!(
            CheckpointerFactory::create(type_, &HashMap::new()).is_ok(),
            "`{type_}` must resolve after Runner::start()"
        );
    }
    let err = expect_err(CheckpointerFactory::create("no_such_type", &HashMap::new()));
    assert!(
        err.message().contains("No checkpointer provider registered"),
        "{}",
        err.message()
    );
}

/// The alias has to point at the *persistence* provider, not at the in-memory
/// one: a malformed persistence conf is a hard error, so an alias resolving to
/// persistence surfaces it while an in-memory provider would just say OK.
#[cfg(feature = "store-sqlite")]
#[test]
fn redis_alias_points_at_the_persistence_provider() {
    Runner::start();
    // `db_type: sqlite` without `db_path` is rejected by the persistence
    // provider — proof of which provider answered.
    let conf = conf(&[("db_type", json!("sqlite"))]);
    for type_ in ["persistence", "redis", "redis_checkpointer_cluster"] {
        let err = expect_err(CheckpointerFactory::create(type_, &conf));
        assert!(
            err.message().contains("requires 'db_path'"),
            "`{type_}` should reach the persistence provider, got: {}",
            err.message()
        );
    }
}

