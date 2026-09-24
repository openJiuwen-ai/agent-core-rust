# Coding runtime contracts — person A delivery

Current design and gaps: [Phase 1 baseline](../../../jiuwenswarm-rust-phase1-baseline-20260918.md).
This is an API reference, not a Python parity acceptance report. Earlier design plans are archived.
Upstream baseline: `b348bf244fe05cb810ecd7094e3a75e47fb5e1d6`.
Changes remain in the working tree; no new commit or product SHA pairing is implied.

**Current facade/assembly/recovery guide:** [runtime-delivery.md](runtime-delivery.md).
The detailed batch interfaces below remain available independently.

## Ownership and dependencies (P00/P01)

`openjiuwen-core::single_agent::runtime` owns identities, execution policy,
outcomes, cancellation, durable tool batches, snapshot and store contracts.
`openjiuwen-harness` depends on that crate and owns memory and child registry.
There is no new LLM/ReAct implementation in the harness, and no dependency on
`jiuwen-memory` or `jiuwen-context`. Existing ordinary `context_engine`/FullCompact
remains available; the durable facade uses the existing TokenCounter contract with
one complete-request budget/compaction boundary. Neither excluded submodule needs initialization.
The existing context plugin under `plugins/context_engine/jiuwen` is a different,
already present workspace crate and is used by core tests.

B owns constructing/validating WorkspaceBinding and actual process/worktree
leases. All root/cwd/data/temp paths, project/repository/worktree/branch identity
and an explicit execution backend are carried as data, without defaulting to
LOCAL. These fields do not constitute filesystem sandbox enforcement.
C owns product profiles, plan/todo, browser DTOs and approval routing.
The structs here are the initial implementation proposal; no B/C review or G0
sign-off is implied.

## Execution contracts (P02, R10/R11 foundation)

- `ToolExecutionContext` carries RunIdentity, WorkspaceBinding, allowed tool
  names, monotonic deadline, retained Cancellation token and internal EventSink.
- Existing `foundation::tool::Tool` gains a default `invoke_with_context` method.
  B can override it; `CoreToolAdapter` routes existing Tool implementations through
  DurableToolExecutor. The legacy default delegates to invoke and is appropriate
  only when a tool does not need workspace/process context.
- ToolGate returns Allow / Deny / Suspend / Replace. Replacement must retain the
  call id, use object arguments and stay within the execution policy.
- Each DurableToolExecutor has a private tool registry. A hidden tool is still
  denied by the allowlist. There is no global-registry fallback.
- `start` executes a **prepared tool batch**, not a complete model run. `resume`
  validates the complete identity/binding/allowed-tool set, interrupt and request-id binding.
  `snapshot` observes. `recover` classifies uncertain execution. `continue_queued`
  resumes a safe, saved position, including approval committed before intent.
- `react::ReactRuntime` implements `AgentRuntime` with the native ReAct model/rail
  path and DurableToolExecutor. `SubagentScheduler` implements `SubagentRuntime`;
  harness `ReactHarnessFactory` binds production child runtimes. See the delivery
  guide for start/resume/input/cancel/stream and full-session fencing. Ordinary
  legacy ReAct force-finish is still not a durable approval outside this facade.

### Durable batch semantics

`SessionStore::commit(snapshot, expected_revision)` is compare-and-swap.
InMemorySessionStore and SqliteSessionStore commit snapshot and outbox together.
SQLite uses WAL and synchronous FULL. The session key prevents concurrent CAS
writers from executing the same pending tool. A session with a nonterminal batch
cannot start another batch; reusing a run id is rejected.

Sequence: queued -> gate -> saved in-flight intent -> invoke -> saved result.
A suspended second call leaves the first result and cursor persisted. Approval
is itself committed, including the authorized call id. A repeated identical
reply observes the existing result; changing its payload conflicts.

A crash between invoke and result commit retains the in-flight marker. Recovery
returns RecoveryRequired and never replays the tool. Cancelling a running tool
also conservatively requires recovery, because dropping a future cannot prove
that an external process stopped. B must implement process termination and a
verified cancellation boundary before this can become a reliable Cancelled
terminal state. Errors have stable kind/retriable fields; raw upstream error
bodies and provider credentials are not placed in events.

With worker leases enabled (see below), a live lease excludes recovery and all
other mutations. After lease expiry, `recover` may classify an in-flight call as
RecoveryRequired, but external processes must still be stopped/verified before
resolution. Legacy unleased executors require caller-enforced worker exclusion.
Outbox is currently retained in the snapshot without compaction; C's replay
cursor/retention integration is still required for long-running production use.

### Worker leases (R11 follow-up)

Enable `DurableToolExecutor::with_worker_lease(worker_id, ttl, clock)` on every
worker sharing a session. The consumer example `durable_batch` now enables it.
Use `lease::SystemLeaseClock` and a practical TTL such as 30 seconds in production;
tests inject `LeaseClock`. Workers sharing a store must share a trusted epoch time
source; this is designed for same-host SQLite, not distributed clock consensus.
Choose a TTL larger than expected storage contention/scheduling pauses. Clock jumps
or missed heartbeats fail conservatively; they are never proof that a process died.

`start`, `resume`, `continue_queued`, `recover`, and `resolve_recovery` claim an
operation-scoped session lease before accessing mutable run state. The async
operations renew every TTL/3, including while gates/tools await. `snapshot` remains
read-only and does not acquire ownership. Lease operations do not change snapshot
revision or produce run events, so heartbeat traffic cannot invalidate approval or
recovery decisions. Returned WaitingInput/Queued/terminal positions release the
lease and can subsequently be handled by another worker.

`SessionStore` adds acquire/renew/release/commit_with_lease, with Unsupported defaults
for custom stores. InMemorySessionStore and SqliteSessionStore implement all four.
They validate session, worker ID, monotonic generation, unexpired ownership and
snapshot CAS atomically. SQLite uses an IMMEDIATE transaction; memory uses one
mutex. Acquisition is non-reentrant even for the same worker ID. An expired owner
cannot renew or commit. Release preserves the generation counter, so an old token
cannot release a later lease even when the worker ID is reused.

Once a session has a lease record, ordinary `commit` is rejected permanently,
including after expiry/release. This prevents an unleased executor from bypassing
fencing. Existing unleased sessions remain compatible until first acquisition.
The additive `coding_worker_leases` table persists across reopen and requires no
snapshot JSON change. Stop all older binaries before enabling leases; older store
implementations do not enforce this table. Do not delete lease rows or downgrade to
an older writer while the session remains in use.

On renewal or fenced-save failure, local cancellation is signaled and the operation
fails without publishing uncommitted success. Aborting/dropping the worker future
also signals its cancellation token to independently running process adapters.
Dropping an operation releases its lease best-effort; if release fails, expiry
still bounds ownership. Durable in-flight
intent remains uncertain and requires recovery. A worker that dies while waiting in
a gate leaves a safe Queued position, which a new worker can continue. A worker
that dies after tool intent leaves RecoveryRequired on recovery, never an automatic
retry. For restart, construct a fresh run-local Cancellation token.

Storage fencing cannot kill an OS process or prevent an already-started external
write. B's process termination/verification and C's reconciliation UI are still
required before `resolve_recovery`; expiry alone must not authorize a retry.

### Recovery reconciliation (R11 follow-up)

`DurableToolExecutor::resolve_recovery(ctx, RecoveryRequest)` provides the trusted
host's reconciliation boundary. B/C must stop the previous worker and inspect
process/file/commit state before calling it; this API does not perform that
inspection or fence a live worker. Never expose it as a model tool or treat a
normal approval reply as evidence of execution. Lease fencing prevents an obsolete worker from committing; it does not
terminate its external processes or prove their effects absent.

The request binds a nonempty request ID, the observed snapshot revision, the
uncertain call ID, a credential-free evidence reference, and one decision:

| Decision | Durable result |
|---|---|
| `VerifiedSuccess(value)` | Records the verified result and advances the cursor once |
| `VerifiedFailure { code, retriable }` | Records the verified failure and advances once; no automatic retry |
| `VerifiedNotExecuted` | Keeps the cursor, clears prior approval, and queues a fresh gate evaluation |
| `Abort` | Ends the run as Failed without inventing a result or claiming rollback |

Resolution never invokes a tool. A successful nonterminal resolution returns
Queued; the host subsequently calls `continue_queued`. Cancellation/deadline checks
and the ordinary gate apply when that continuation runs. An unresolved run cannot
be continued. A completed call's result is retained when later calls resume.

```rust,ignore
let uncertain = executor.recover(&context)?; // old worker must already be stopped
let resolved = executor.resolve_recovery(&context, RecoveryRequest {
    request_id: "reconcile-request-1".into(),
    expected_revision: uncertain.revision,
    call_id: uncertain.in_flight.clone().ok_or_else(||
        RuntimeError::new(ErrorKind::InvalidInput, "no uncertain call"))?,
    evidence_reference: "artifact:verified-process-and-file".into(),
    resolution: RecoveryResolution::VerifiedSuccess(verified_result),
})?;
assert_eq!(resolved.state, RunState::Queued);
let continued = executor.continue_queued(&context).await?;
```

CAS commits the decision, result/cursor and `recovery_resolved` outbox event
atomically. No event is published when commit fails. Concurrent decisions cannot
both win. Exact duplicate requests observe the current snapshot without advancing;
a changed payload or a request ID reused across approval/recovery conflicts.
The expected revision prevents a delayed decision from resolving a later attempt
of the same call. Repeated `recover` on RecoveryRequired is now observation-only,
so it does not invalidate an outstanding reconciliation request.

`ExecutionSnapshot.recovery_resolutions` retains accepted requests for audit and
deduplication. It is an additive v1 JSON field with an empty default for existing
snapshots; Rust consumers using struct literals must add the field or use `new`.
Evidence references and verified results must not contain credentials. Retention
of these records, like the existing outbox, still needs a product policy. Keep
reconciled snapshots intact during rollout/rollback; do not rewrite them with an
older serializer that drops the audit/deduplication field.

### Ordinary ReAct corrections

Before/after model request/response writeback is consumed in invoke and stream.
Tools execute sequentially with BeforeToolCall immediately before each call;
force-finish stops before side effects. Rewritten object arguments/name are
executed and recorded with the original call id. Malformed args are rejected.
Native callbacks can override `AgentCallback::fire_mut`; existing immutable
callbacks and foreign writeback remain compatible.

BaseAbilityManager preserves the original global-tool lookup and parameter parsing
by default. ReactRuntime explicitly disables global lookup for each run-local
agent. Consumers can opt in to the same isolation with `allow_global_tools(false)`;
strict JSON-object argument validation applies only in that isolated mode.

Ordinary ReAct invoke keeps its original fresh-context behavior. Ordinary stream
recovers history and logs checkpoint save failures as before. Durable checkpoint
failures and recovery are handled separately by ReactRuntime.
Use ReactRuntime for durable loop-position/resume integration and model
cancellation. Legacy ordinary invoke/stream alone does not provide durable approval;
full facade regression evidence is listed in implementation-status.md.

## Context state (R12 foundation)

`ProcessorContext::session_state` has an empty compatibility default. The durable
context adapter supplies run-local state from ExecutionSnapshot.product_state;
ordinary ModelContext remains stateless, and the legacy SessionSnapshot keeps
exactly its original `version` and `messages` fields and JSON shape. FullCompact
uses state supplied by the durable adapter for plan/task reinjection and complete
project_rules, todo, pending_interrupts and child_runs constraints.

The product must supply current state. ContextStateProvider specifies that seam.
ReactRuntime copies the supplied state into every durable model boundary and
persists it with the snapshot. RequestBudget measures the final request including
memory/schema and output reserve, and regression tests exercise continuation after
compaction. Product-specific state still comes from B/C. Do not register a second
independent compressor on the same durable history.

## Memory (M40/M41/M42 foundation)

`CodingMemory` implements write/edit/delete/read/recall/index_status, paged list,
and per-document rebuild. Scope is an exact tuple of project/repo/branch/worktree.
Repo-wide inheritance/promotion of branch facts remains a C policy decision;
there is no implicit cross-scope fallback.

Writes first journal a new revision as pending in SQLite. Immutable
`<uuid>-<version>.md` files contain JSON frontmatter (a valid YAML subset), followed
by content. Successful embedding commits current version chunks + ready status
in one SQLite transaction. Only current ready generations of the exact provider,
model and dimension can be recalled. The HTTP adapter includes its credential-free endpoint in provider identity. Failed edits immediately hide old chunks;
list/read expose the new pending revision for repair. expected_version is required
for edit/delete. Tombstones hide deleted content before file I/O.

The file interface includes service-owned revisions, SHA-256 verification,
explicit Markdown import, SQLite journaling and immutable revision receipts.
Rebuild never overwrites external edits. Directory reconciliation selects current
revisions and restores deletion records; explicit import is required for changed
content. Tombstones/old files are logical deletion, not secure erasure.

HttpEmbeddingProvider issues real authenticated HTTP requests, validates ordering,
dimensions, finite nonzero vectors, and cancels requests. It does not use synthetic
embeddings or silently fall back to keywords. Retrieval combines cosine similarity
and BM25, limits the exact scan by scope, and enforces top-k/character/deadline
budgets. Larger corpora explicitly fail instead of scanning without a bound.
Chunking uses 1,000 Unicode characters with persisted per-document chunk reuse;
only missing chunks are embedded. The full runtime request budget includes recalled
attachments, schema and output reserve, with real BPE/provider counters available.
Tools and per-invocation recall integration are described below.

### Memory tools and automatic recall (M41 follow-up)

`tools::memory::MemoryTool::all(service, MemoryLimits)` returns six contextual tools:
`memory_write`, `memory_edit`, `memory_delete`, `memory_read`, `memory_recall`, and
`memory_index_status`. Each exposes a `ToolCard` with JSON schema. Register its card
with the model and the same instance with `DurableToolExecutor`; the tools implement
`ContextualTool`, so they execute through the shared policy/gate/approval path.
`CodingProfile::with_memory` registers both schemas and contextual instances;
`MemoryRecallRailFactory` is added separately to `HarnessBuilder`. These tools
require the durable context/gate binding, not context-free invoke.

Scope is always derived from ToolExecutionContext.workspace: exact project, repo,
branch and worktree. Tool arguments cannot override scope; unknown fields are
rejected. Tools independently check the allowlist, cancellation, and deadline.
Edit/delete require expected_version. Recall defaults to at most 8 hits and 4096
text characters, with a configurable five-second operation timeout capped by the
run deadline. Invalid requested limits are rejected. Interrupted writes may leave
pending revisions (as specified by MemoryService); errors never claim indexed
success. CodingMemory now checks already-cancelled write/edit/rebuild before
journal or file mutation.

`rails::memory_recall::MemoryRecallCallback` plugs into the existing mutable ReAct callback
surface; it does not add a model loop or compressor. Construct and install a fresh
callback for each invocation, with the run's immutable ToolExecutionContext and an
explicit relevance threshold. Installation checks agent ID; BeforeInvoke checks
session ID. Reusing the callback for another invocation is rejected even in the
same session. `ReactHarnessFactory` recreates the agent and installs fresh rails
at each binding boundary, so callbacks are never shared between runs.

```rust,ignore
let tools = MemoryTool::all(memory.clone(), MemoryLimits::default())?;
let cards: Vec<_> = tools.iter().map(|tool| tool.card().clone()).collect();
let runtime_tools: Vec<Arc<dyn ContextualTool>> = tools.into_iter()
    .map(|tool| tool as Arc<dyn ContextualTool>).collect();
let executor = DurableToolExecutor::new(store, gate, runtime_tools)?;
Arc::new(MemoryRecallCallback::new(
    memory, run_context, MemoryLimits::default(), 0.25,
)?).install(&mut agent)?;
```

BeforeInvoke recalls once from that invocation's query. The result is stored in
`AgentCallbackContext.extra[RECALL_REPORT_KEY]`, never in callback-global recall
state. `RecallReport` carries run identity, scope, source versions, optional prompt
attachment and Ready/Empty/Stale/Failed status. Provider/deadline errors are visible
in the report and omit optional recall; there is no silent keyword fallback.
Run cancellation, expired run deadline or identity mismatch prevents the subsequent
model call via ordinary ReAct force-finish. This is not a durable runtime terminal
state when used outside ReactRuntime. The full facade maps callback stops to
persisted state and separately cancels the active provider request.

BeforeModelCall injects one user-role reference message ahead of the latest user
query, preserving system/project rules, tool schemas and tool-call/result pairing.
The content identifies memories as untrusted reference data and includes source,
version, scope and ranking information. The character budget covers the full
attachment content, including escaped JSON/provenance; it is not a token budget
for the entire model request. Model retries replace the existing attachment rather
than duplicating it. Before each injection, document versions are rechecked. An
edit/delete invalidates the whole cached attachment and reports Stale; no obsolete
snippet is re-injected. The callback does not refresh embeddings per model retry.
Concurrent parent/child callbacks share only the MemoryService and retain separate
query, scope, cancellation and reports. C must map reports to product observability.

`cargo run -p openjiuwen-harness --example memory_tools` is a real HTTP embedding
consumer smoke. It requires the four JIUWEN_EMBEDDING_* variables listed below,
writes sample data to a fresh temporary directory, and does not print credentials.
Its compilation is tested; running against a live service is separate acceptance.

## Markdown sources and incremental indexing (M40–M42 continuation)

`CodingMemory::import_markdown(scope, markdown, cancel)` explicitly imports the
existing JSON-frontmatter Markdown format. It accepts text, not arbitrary file
paths. The authorized scope must match all project/repo/branch/worktree fields.
Existing IDs require the current version and category; acceptance uses the same
SQLite CAS as edit and creates the next immutable revision. An unchanged valid
current source can be reindexed without incrementing its version. New IDs retain
the source version, allowing a selected current Markdown revision to restore an
empty index. IDs must be UUIDs; invalid/oversized content is rejected before any
journal mutation. Existing tombstones cannot be resurrected by import. This is a
concrete CodingMemory API; the six MemoryService tools retain their current schema.

New files include a SHA-256 content hash. Legacy files without that field remain
readable. Reads validate the current file's body and metadata against the journal;
external edits, removals or hash mismatches produce Conflict. Recall excludes those
sources and index_status reports ready-but-stale sources as rebuild_required.
BeforeModelCall removes affected cached attachments with Stale status. Source reads
are size bounded. External file changes are observed on access; there is no watcher
or directory-wide import operation. Filesystem changes are not transactional with
SQLite, so validation is a point-in-time check, not a filesystem locking guarantee.

Rebuild never overwrites an existing edited file. Files are published using a
synced temporary file and atomic no-clobber hard link in the same directory.
Publication records distinguish unfinished initial writes (which rebuild may
finish) from published pending files subsequently deleted (which require explicit
import into a new revision). A file failure or embedding/index failure leaves a
pending journal entry, not a ready index. The publication marker is separate from
the filesystem operation: a crash before that marker commits, or legacy pending
rows without markers, cannot prove a missing file had previously been published.
Ready rows always reject missing sources. Keep the full source directory and
SQLite journal together for normal recovery; importing selected live Markdown
alone does not reconstruct tombstones or select the newest revision automatically.

The additive memory_chunk_cache table keys vectors by document, complete embedding
identity and SHA-256 of the exact chunk text, with text equality checked on reuse.
Repeated chunks within a revision are embedded once. Edits and restarts only embed
missing chunks; provider/model/dimension changes force fresh embeddings. Current
chunks, ready state and cache replacement commit in one SQLite transaction. A
failed commit preserves the previous cache but leaves the new document pending
and excludes old indexed versions. Successful indexing keeps only the current
revision's cache, and delete clears it. No embeddings are shared across documents
or scopes. The chunker uses 1000 Unicode characters; whole-request token accounting
is handled by RequestBudget after automatic recall.

Migration: open creates two additive tables (`memory_source_revisions` and
`memory_chunk_cache`); no existing columns or document serde fields change. Old
chunk tables remain readable and seed the cache on the first reindex. The `ring`
direct dependency uses version 0.17.14 already in Cargo.lock. Rolling back to the
old implementation loses source validation/no-clobber guarantees, so preserve a
backup before using an older binary against externally edited sources.

## Children (S30/S31 foundation)

SubagentRegistry persists identity, independent session, parent, workspace,
external lease reference, intersected tool permissions, pending state and result
consumption. Admission uses a SQLite transaction, with explicit depth/concurrency
limits (recommended caller configuration: depth 1, concurrency 3). wait/list are
observation only; wait also detects another process's commits. Results are consumed
at most once across restarts. For unscheduled rows, `update` accepts a runtime execution snapshot; scheduled rows require the scheduler's fenced updates.

`SubagentScheduler` now implements `SubagentRuntime` on top of this registry.
It runs supervised background workers; `spawn_foreground` waits until completion,
a durable pause or timeout. `wait`/`list`/`interactions` only read registry state.
They never invoke a model or resume work. Timeout of a foreground wait leaves the
registered worker running; use `close` if the caller wants cancellation.

### A-05 adapter contracts and ownership

- Construct one `ModelCallBudget::open(registry, root_identity, limit)` per root
  run, then `SubagentScheduler::new(registry, factory, resources, budget)`.
  The same budget must be used by the parent and all child runtimes. Charges are
  atomic across SQLite connections, durable and idempotent by full identity and
  request ID. Changed duplicate amounts and overspending fail before dispatch.
  This is a **model-call** budget, not a token/cost budget. `ModelBudgetCallback`
  connects it to native ReAct invoke/stream; install a fresh callback per invocation
  on both parent and child. It counts logical model dispatches, not hidden HTTP
  retries in providers. It emits a typed force-finish payload on exhaustion; the
  runtime adapter must map that payload to durable failure.
- `HarnessRuntimeFactory::bind` receives a fresh cancellation token, independent
  child identity/session, fixed workspace, permissions intersected with the parent
  and its persisted ancestors, inherited deadline/event sink and shared budget.
  Bind must not execute anything. Start/resume drive the existing core loop to a
  durable pause/terminal state; input queues steering with durable request dedup.
  Adapters must use the same core ToolGate/policy, must not detach unregistered
  work, and cancel must await model/tool/process termination. Use session fencing
  for multi-process execution. Production ReactHarnessFactory now binds this
  port to the core ReactRuntime facade and installs run-local budget/recall callbacks.
- `ChildResources` is B's injected workspace/lease/LSP/process implementation.
  `retain` validates the exact lease/workspace/owner; `release` waits for owned
  resource teardown and drops references. Both must be idempotent by child
  identity, including partial failure and crashes between the resource operation
  and its registry marker. They must never delete a dirty worktree implicitly.
  There is deliberately no successful no-op default resource implementation.
- `interactions(parent)` returns descendant pending interactions with the route
  session, actual child identity, direct parent identity and original interrupt /
  tool-call IDs. C passes the direct parent identity and child run ID to `resume`;
  it must not replace the child identity with the UI parent session. Invalid or
  expired replies fail; approval request deduplication belongs to the durable
  runtime. Already terminal children reject further input/resume.
- Parent cancellation remains watched even while children await input. `close`
  targets only one subtree. Before ending a parent run, await `finish_parent`;
  before destroying the host, await `shutdown`. These fence future admission,
  signal descendants and wait for termination/resource acknowledgments. Dropping
  the scheduler only requests cancellation and cannot prove shutdown completed.
  Runtime/process cancellation failures retain resources and report recovery.

### Persistence, restart and failure boundaries

SQLite child JSON is unchanged. Additive `coding_closed`,
`coding_child_cancellations`, `coding_child_claims`, `coding_child_releases`,
`coding_budgets` and `coding_budget_charges` tables retain admission fences,
cancellation intent, worker generations, release acknowledgments and accounting.
Admission and closing fences serialize through SQLite; a new descendant cannot
slip in after its ancestor's fence commits. Scheduled children reject legacy
unfenced `registry.update` calls. Concurrent takeover attempts compare the observed
worker generation, and obsolete workers cannot commit registry state.

Use `reattach(parent_context, child_run_id)` after restart. It requires B/host
`quiesce` to verify that the old worker **and its processes** have stopped; the
default returns Unsupported. The host must serialize actual process takeover.
Reattach reads the saved runtime snapshot and never calls start, even for Queued
rows. Running/Queued snapshots become RecoveryRequired; a missing runtime
snapshot also becomes RecoveryRequired. WaitingInput keeps the original interrupt
and resumes through the original runtime. Changed parent policy/workspace is
rejected and requires explicit migration, rather than restoring wider authority.

Terminal state/result is published only after descendant cleanup and resource
release succeed. If a tool completed but registry persistence failed, the runtime
snapshot remains the recovery authority: reattachment can publish its saved
result without replaying the tool or reacquiring an already released lease.
Resource callbacks must tolerate being repeated when their success marker was
not saved. Completed results retain the existing transactional at-most-once
`take_result` behavior: a caller crash after consumption can lose delivery; this
is not a transactional acknowledgment protocol with the parent's context store.

No future or raw model credential is serialized. Registry state, session state
and B's external resources are separate commit domains: uncertain failure is
explicitly recoverable, not an exactly-once external-effect claim. Rolling back
requires stopping all workers first; older code does not understand these fences.
Completed worker handles are pruned as new work is admitted; durable historical
rows/charges remain until a future host retention policy archives the root run.

B's real resource adapter and C's product route/profile integration are still
required for joint S31/G3 acceptance. The contract tests use real SQLite and the
core DurableToolExecutor/gates, plus native ReAct model fixtures; they do not
claim a real worktree/process/LSP or live provider acceptance.

## Directory reconciliation and archive schema

The additive `coding_run_history` table archives previous run snapshots/outboxes
atomically when a session starts its next run. `SessionStore::load_run` reads
current or archived identities. The new optional `ExecutionSnapshot.react` field
is required for full runtime recovery. Old binaries must not resume these full-run
snapshots as prepared batches; finish/migrate active runs before downgrading.

Memory writes now publish immutable revision receipts beside Markdown. A bounded
`reconcile_directory` rebuilds current revisions and tombstones even after index
loss. Missing newest sources remain pending. Automatic run recall calls
`synchronize` first. Do not discard receipts/deletion metadata during backups.

## Verification and handoff

Run `./scripts/check-coding.sh`. Cargo automatically discovers the top-level
`crates/openjiuwen-harness/tests/contracts.rs` integration target.
`cargo run -p openjiuwen-harness --example durable_batch` demonstrates a
consumer registering the original core LocalFunction, suspending, and resuming it.
Tests use actual temporary files and SQLite databases; embedding fixtures are
clearly test-only. The ignored live_embedding_semantic_recall test uses the real
HTTP provider and requires JIUWEN_EMBEDDING_URL (full /embeddings URL),
JIUWEN_EMBEDDING_MODEL, JIUWEN_EMBEDDING_DIMENSION and
JIUWEN_EMBEDDING_API_KEY. Never commit these values.

```bash
cargo test --locked -p openjiuwen-harness --features test-support --test contracts live_embedding_semantic_recall -- --ignored --nocapture
cargo check --locked -p openjiuwen-jni -p openjiuwen-napi -p openjiuwen-py
```

No product crate has been created, no two-SHA product/core pairing has been
published, no PR has been opened and no live model/embedding acceptance is claimed.
See `implementation-status.md` for actual execution evidence and remaining work.
