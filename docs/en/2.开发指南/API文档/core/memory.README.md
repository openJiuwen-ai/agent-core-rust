# memory

Facade: `crates/core/src/memory.rs`. Memory is the orchestration layer between storage SPIs and Agent/Workflow features. Public engine namespaces are split by capability:

**Features**: Root contracts are always present; engines follow `memory-*` features

**Types / traits / submodules**:

| API | Description |
| --- | --- |
| [long_term / graph / lite / external](memory/memory.md) | Core interfaces, usage contracts, and examples |
| [LongTermMemory / LongTermMemoryBuilder](memory/long_term_memory.md) | Backend injection, construction, storage SPIs, message history, and complete example |

[Back to core overview](../core.README.md)

### Standalone Lite long-term memory

Enable `memory-longterm-lite` explicitly to use `LongTermMemoryLite` through `openjiuwen_core::memory::long_term_memory_lite`. Implement the v3 `HostMemoryStorage` interface and optionally supply an `Embedding` implementation. `write_with_records` prioritizes supplied records and extracts from messages when the record list is empty. Use `recall`, `update_record`, and `delete_records` for lookup and mutations. Storage operations are scoped by `user_id` and propagate host storage errors.
