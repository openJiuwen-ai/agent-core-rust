# store

源码门面：`crates/core/src/store.rs`。Store 将存储 SPI 和默认后端按能力分组，供 Session、Memory、A2A 和 Workflow 注入。

**feature**：核心接口始终存在；后端按 feature 提供

**类型 / trait / 子模块**：

| 接口 | 说明 |
| --- | --- |
| [BaseKVStore / BaseDbStore / BaseVectorStore](store/store.md) | 模块核心接口、使用约束和样例 |

[返回 core 总览](../core.README.md)
