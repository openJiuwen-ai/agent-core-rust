# openjiuwen_core::memory

[Module overview](../memory.README.md)

Facade: `crates/core/src/memory.rs`. Memory is the orchestration layer between storage SPIs and Agent/Workflow features. Public engine namespaces are split by capability:

| Path | Capability | Feature |
| --- | --- | --- |
| `memory::long_term` | `LongTermMemory`, builder, message/memory operations, and configuration | `memory-longterm` |
| `memory::graph` | Graph memory, entity/relationship extraction, and retrieval | `memory-graph` |
| `memory::lite` | Lightweight local memory | `memory-lite` |
| `memory::external` | External `MemoryProvider`, events, and injection protocol | `memory-external` |
| `memory::dreaming` | Background dreaming and memory organization | `memory-dreaming` |
| `memory::errors` | Memory-specific errors | Always present |
| `memory::long_term_memory_contract` | Long-term memory construction contract and boundary types | Always present |
| `memory::memory_events` | Memory lifecycle events | Always present |

## Long-term memory

Use `LongTermMemory::builder()` to inject KV, a `BaseMemoryIndex`, a model, message storage, embeddings, and configuration. Import the storage types selectively from `openjiuwen_core::store`. Writes, retrieval, updates, and deletes are async; handle `BaseError` and choose scope/user identifiers in the application.

```rust
fn memory_type() -> Option<openjiuwen_core::memory::long_term::LongTermMemory> {
    None
}
```

See [Long-term memory public API](../../LongTermMemory.md) for a complete construction example and method list. `agents::MemoryRail` requires `memory-external`; `agents::ReActAgentMemoryRail` requires `memory-longterm`. Both integrate with the Agent lifecycle through the [Rail contract](../agents/rail/rail.md).

ReAct long-term memory rails skip the failed portion of recall and continue the turn. Background write errors can be retrieved by waiting for pending work. See [Memory rails](../agents/rail/rail.md#memory-rails) for fallback behavior and prompt data boundaries. Direct calls to this module retain their return values and error handling.

## Boundaries

Memory engines do not own a global lifecycle for application database connections. Stores, models, and indexes passed to a builder must remain available while in use. `memory-external-openjiuwen` enables the OpenJiuwen external plugin adapter; dynamic library loading also requires `plugin`.
