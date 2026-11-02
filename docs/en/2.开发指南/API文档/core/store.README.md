# store

Facade: `crates/core/src/store.rs`. Store groups storage SPIs and default backends for injection into Session, Memory, A2A, and Workflow.

**Features**: Core interfaces are always present; backends follow feature gates

**Types / traits / submodules**:

| API | Description |
| --- | --- |
| [BaseKVStore / BaseDbStore / BaseVectorStore](store/store.md) | Core interfaces, usage contracts, and examples |

[Back to core overview](../core.README.md)
