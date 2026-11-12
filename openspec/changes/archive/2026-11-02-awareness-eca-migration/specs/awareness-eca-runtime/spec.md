# Spec: awareness-eca-runtime

## ADDED Requirements

### Requirement: awareness ECA runtime SHALL be Rust native

Rust `crate::awareness` SHALL implement the structured-condition ECA
（Event-Condition-Action）runtime previously carried by the Java
`com.openjiuwen.core.awareness` package in `Jiuwen-BBP/openjiuwen_extension` —
the `information` centre port and the complete `trigger` runtime (condition
tree, composite evaluation, driving cycles, execution gateway, permission
policy, run worker, time/signal/perception sources, store, validation, and
lifecycle assembly).

The Java implementation SHALL be the single source of truth (there is no
Python original); the `expression` package SHALL NOT be ported by this change.

#### Scenario: event condition fires end to end

- **WHEN** an `InformationEvent` arrives whose type matches an enabled
  `EventCondition` definition (optionally guarded by time-window and signal
  leaves)
- **THEN** `materialize_event` SHALL create a `TriggerRun` for every matching
  definition (fan-out, capped by a limit)
- **AND** the worker SHALL claim, dispatch through the `ExecutionGateway`, and
  persist the terminal state transition

#### Scenario: composite condition paths are preserved

- **WHEN** an event or signal arrives for a definition whose condition is an
  `AllOf`/`AnyOf` composite
- **THEN** the store SHALL evaluate it through the four Java-parity paths:
  single event with guards, N-event `AllOf` aggregation, pure-signal composite
  (edge-state debounced), and mixed event+signal re-evaluation

### Requirement: run worker SHALL keep the deterministic claim/dispatch/retry loop

`TriggerRunWorker` SHALL expose a deterministic single step
(`run_once(now)`) that recovers expired leases and overdue retries, claims
`ACCEPTED` runs, marks them `RUNNING`, dispatches through the
`ExecutionGateway`, persists the transition, and publishes `TriggerObserver`
events **after** each durable state change.

Retries SHALL use exponential backoff `backoff_base * 2^(attempt-1)`;
non-idempotent actions SHALL never retry; exhausted timeout budget SHALL
persist as `TIMED_OUT` rather than `FAILED`.

#### Scenario: retry backoff honours idempotency

- **WHEN** a dispatched action fails and the resolved `RetryPolicy` allows
  retries
- **THEN** the next attempt SHALL be scheduled at `backoff_base * 2^(attempt-1)`
- **AND** a non-idempotent action SHALL transition straight to a terminal
  failure state with no retry

### Requirement: awareness SHALL sit at layer 2 with a narrow dependency set

`crate::awareness` SHALL only name `crate::common` plus external crates
(`log`, `serde_json`, `rusqlite` behind the `awareness-sqlite` feature,
`chrono`, `tokio`). It SHALL NOT name `session` / `context` / `memory`, any
layer-3-or-above module, `crate::jiuwen_*` submodule paths, or the
`global_*` port singletons.

This SHALL be enforced by `crates/core/tests/arch_awareness_layers.rs` (the
sixth architecture gate), mirroring `arch_memory_layers.rs`.

#### Scenario: architecture gate detects a violation

- **WHEN** a source file under `src/awareness/` contains a forbidden
  `crate::session` / `crate::workflow` / `crate::jiuwen_` reference in code
  (not in a comment)
- **THEN** `arch_awareness_layers` SHALL fail, naming the file and line

### Requirement: persistence SHALL be a new-versioned SQLite schema

The SQLite store SHALL use a fresh schema (Java `trigger-runtime.db` files
SHALL NOT be read — the format is explicitly incompatible). Schema evolution
SHALL go through `PRAGMA user_version` ordered migrations, not only
`CREATE TABLE IF NOT EXISTS`. Concurrent single-instance liveness SHALL use
the sentinel-row runtime lock with lease/heartbeat TTL and stale-lock
auto-recovery; definition updates SHALL use optimistic locking on a revision
column.

#### Scenario: revision conflict surfaces as a typed error

- **WHEN** a definition update is persisted with a stale revision
- **THEN** the store SHALL return `TriggerStoreError::RevisionConflict` and
  SHALL NOT overwrite the newer row

#### Scenario: stale runtime lock is recovered

- **WHEN** acquiring the runtime lock hits an existing row whose heartbeat is
  older than the lease TTL
- **THEN** the lock SHALL be considered stale and taken over

### Requirement: scheduling SHALL stay deterministic and host-driven

All "now" decisions SHALL come from an injected `Clock` trait; the runtime
SHALL NOT own a tokio runtime — `TriggerRuntime::start` SHALL be invoked
within a runtime context and host wake-up loops as spawned tasks, mirroring
the Java design where the host owns the `ScheduledExecutorService`.
Definition changes SHALL interrupt the time source's sleep promptly
(`notify_definition_changed`).

#### Scenario: mutable clock drives the time source deterministically

- **WHEN** tests advance a `MutableClock` past a definition's `next_fire_at`
- **THEN** the time source SHALL materialize the due occurrence without
  relying on wall-clock timing

### Requirement: feature tiers SHALL allow L0 to shed persistence

`awareness-core` SHALL compile with no C dependencies (models, evaluation,
sources, worker, information port, in-memory/default implementations).
`awareness-sqlite` SHALL gate `dep:rusqlite` and the `store/sqlite/` tree.
Both SHALL be in the `full` closure; the `l0` device profile SHALL omit them,
`l1` and above SHALL include them.

#### Scenario: core tier builds without SQLite

- **WHEN** `cargo check -p openjiuwen-core --lib --no-default-features
  --features awareness-core` is run
- **THEN** it SHALL compile with no `rusqlite` dependency pulled in
