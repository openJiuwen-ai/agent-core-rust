# memory

Facade: `crates/core/src/memory.rs`. Memory is the orchestration layer between storage SPIs and Agent/Workflow features. Public engine namespaces are split by capability:

**Features**: Root contracts are always present; engines follow `memory-*` features

**Types / traits / submodules**:

| API | Description |
| --- | --- |
| [long_term / graph / lite / external](memory/memory.md) | Core interfaces, usage contracts, and examples |
| [LongTermMemory / LongTermMemoryBuilder](memory/long_term_memory.md) | Backend injection, construction, storage SPIs, message history, and complete example |

[Back to core overview](../core.README.md)
