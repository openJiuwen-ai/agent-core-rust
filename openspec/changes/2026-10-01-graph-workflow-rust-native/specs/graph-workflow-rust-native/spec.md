# Spec: graph-workflow-rust-native

## ADDED Requirements

### Requirement: graph engine SHALL be Rust native

Rust `crate::graph` SHALL implement the complete graph execution engine previously
carried by the Python `openjiuwen.core.graph` package — Pregel BSP super-step loop,
channel layer, stream actor, interrupt/resume, and checkpoint state — rather than
exposing only the interface surface the session/runner layer references.

The upstream source of truth SHALL be Python `openjiuwen/core/graph` v0.1.19.
The Java port at `Jiuwen-BBP/openjiuwen_src/.../core/graph` SHALL be used for
cross-checking only, never as an implementation reference.

#### Scenario: super-step loop runs a graph end to end

- **WHEN** `Pregel::run` is invoked on a compiled linear graph
- **THEN** it SHALL execute super-steps until no node is ready and the message buffer is empty
- **AND** it SHALL return `PregelRunOutcome::Completed` (Python returns `{}` — results live in session state, not the return value)

#### Scenario: CNF barrier groups are honoured

- **WHEN** a `wait_for_all` node has mutually-exclusive branch predecessors
- **THEN** `resolve_barrier_groups` SHALL group single-branch predecessors into OR-groups
- **AND** `BarrierChannel::is_ready` SHALL return true when every OR-group intersects `received`
- **AND** the behaviour SHALL NOT degrade to Java's flat-`Set` strict equality

### Requirement: workflow layer SHALL be Rust native with Python-parity fields

Rust `crate::workflow` SHALL implement the complete workflow layer — component
ability matrix, condition evaluation, graph construction, and compile-to-graph.

`NodeSpec` SHALL carry `max_retries` and `timeout`; `WorkflowSpec` SHALL carry
`stream_source_groups`. Both SHALL be honoured at runtime. (The Java port dropped
these; they are required for correct streaming and node-level fault tolerance.)

#### Scenario: node-level retry fires on failure

- **WHEN** a node's ability raises a retryable error and `max_retries > 0`
- **THEN** the engine SHALL retry up to `max_retries` times
- **AND** `GraphInterrupt` SHALL NOT be retried
- **AND** a timeout SHALL be wrapped as `BaseError` so it is not captured by the workflow-level timeout handler

#### Scenario: streaming source groups align with barrier groups

- **WHEN** a consumer node has multiple stream producers, some mutually exclusive
- **THEN** `stream_source_groups` SHALL use `resolve_barrier_groups` to merge exclusive producers into OR-groups
- **AND** source keys SHALL be `"{producer_id}-{ability}"` with **lowercase** ability name

### Requirement: graph SHALL NOT depend on workflow

`crate::graph` SHALL NOT reference `crate::workflow`. Shared execution-surface types
(`ComponentAbility`, `CompIOConfig`) SHALL live in `crate::graph::io`; workflow-side
stream topology SHALL reach graph through the `StreamTopology` trait.

This SHALL be enforced by `crates/openjiuwen-core/tests/arch_graph_independence.rs`.

#### Scenario: architecture gate detects a violation

- **WHEN** a source file under `src/graph/` contains a `crate::workflow` reference in code (not in a comment)
- **THEN** `graph_must_not_depend_on_workflow` SHALL fail, naming the file and line

### Requirement: interrupt SHALL carry multiple values

`GraphError::Interrupt` SHALL hold `Vec<Interrupt>` rather than a single interrupt,
matching Python's `Interrupt | tuple[Interrupt, ...]`. (The Java port collapsed this
to a single `Interrupt`, losing information when concurrent nodes request input.)

#### Scenario: concurrent interrupts are preserved

- **WHEN** two nodes in the same super-step both raise interrupts
- **THEN** both SHALL be present in the propagated `GraphError::Interrupt`

### Requirement: porting parity SHALL be tracked

A machine-checkable mapping from Python source files to Rust targets SHALL be
maintained at `docs/align/graph_workflow_pairs.tsv`, with a validator
(`docs/align/validate_graph_workflow_pairs.sh`) that checks the table's shape,
Python-side existence, and Rust-side status consistency.

#### Scenario: validator catches a status inconsistency

- **WHEN** a row is marked `aligned` but the Rust target file does not exist
- **THEN** the validator SHALL exit non-zero and name the row
