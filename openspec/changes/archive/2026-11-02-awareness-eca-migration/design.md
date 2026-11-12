# Design: awareness-eca-migration

> 本文记录**决定方案形态的架构决策**与**关键事实**，供日后回溯。
> 实现来源：`Jiuwen-BBP/openjiuwen_extension/src/{main,test}/java/com/openjiuwen/core/awareness/`（只读基准）。

## 1. 已核实的关键事实

1. **core 零 awareness 代码**：`lib.rs` 无声明、全仓 grep 零结果、`docs/api/public-api.html` awareness 条目全标「—（Rust 侧无对应）」。
2. **子模块仓不可达**：`jiuwen-awareness` 子模块 pinned `ffa0a55`（来自 `6190255 "chore: add core capability submodules"`，Rui Wang，2026-09-15），但本机 HTTPS 凭据（`lili0088`）「can not read project」、SSH publickey 被拒——故弃子模块落点，改主库 `crate::awareness`。
3. **awareness 自包含度高**：Java 侧非 JDK 外部依赖仅 3 处——slf4j（6 文件）、jackson `ObjectMapper`（仅 `SqliteCodec`）、`OjwLogSupport`（仅 `TriggerRunWorker`）。Rust 侧对应 `log` / `serde_json`，均已在 workspace。
4. **依赖方向单向**：`trigger → information`（13 文件）；`expression` 与 `trigger` 零耦合（expression 不迁的直接依据）。
5. **调度模型是确定性的**：`ScheduledTimeSource` 的 executor 只承载 wake-up 循环，所有 now 决策来自注入 `Clock`；`TriggerRunWorker.runOnce(Instant)` 是可独立测试的确定性单步（recover → claim → dispatch → persist → observer 事件**在持久化之后**发）。
6. **core 的 tokio 约定**：不自持全局 runtime，`tokio::spawn` 假设调用方在 runtime context（`runner/runner.rs:350` 注释明示 JNI/PyO3 绑定自带 runtime 驱动）——与 Java 版「TriggerRuntime 不拥有 ScheduledExecutorService，宿主持有」**语义同构**。
7. **rusqlite 已 optional**（`store-sqlite` feature，`bundled`，钉 0.32）；`chrono` 现配置 `clock+std` **无 tz 数据库**。
8. **领域表先例**：`single_agent/runtime/store.rs` 的 `SqliteSessionStore`——领域强相关 schema 放领域模块内 + rusqlite feature 门控，不下沉 `crate::store`。
9. **门禁先例**：`arch_memory_layers.rs` 源码扫描式（黑名单 = 第 3 层+ + 同层 + `crate::jiuwen_` + global 端口；白名单 = 第 1 层兄弟；另断言不依赖 harness）。
10. **Java 版 schema 演进过**：`SqliteRuntimeLock` 有 `ALTER TABLE ... ADD COLUMN last_heartbeat_ms`——Rust 版必须保留版本化迁移，不能只 `CREATE TABLE IF NOT EXISTS`。

## 2. 架构决策（D1–D10）

| # | 决策 | 要点 |
|---|---|---|
| **D1** | 落点：`crate::awareness`，第 2 层 | 门面 `awareness.rs`（模块注释含 Layering 图，照 `memory.rs` 风格）+ `awareness/` 内部树。`jiuwen-awareness` 子模块登记**原样保留**（复刻 `crate::memory` vs `src/jiuwen-memory` 并存先例，AGENTS.md 已有「无关」措辞） |
| **D2** | 依赖白名单：`common` + 外部 crate | 不依赖 `session` / `context` / `memory` / `store` / `tools` / `models`；不经 `global_*` 端口取单例。sqlite 表内聚 `awareness/trigger/store/sqlite/`（先例 8） |
| **D3** | 异步：不自持 runtime，tokio 任务承载循环 | `TriggerRuntime::start()` 要求在 runtime context 内调用（对齐事实 6），内部 `tokio::spawn` 三类任务：时间源 wake-up 循环、worker tick、信号轮询。Java 的 `wakeLock + volatile definitionChanged` → `tokio::sync::watch`/`Notify`；`runOnce(Instant)` 保留为 `pub(crate) async fn run_once(&self, now)` 可测单步 |
| **D4** | 错误：模块内 `errors.rs` | 对齐 `memory::errors` 先例，不占 `common::StatusCode`。`TriggerStoreException` → `TriggerStoreError`；`TriggerRevisionConflictException` → 独立变体 `TriggerStoreError::RevisionConflict`；checked 异常全数 → `Result` |
| **D5** | serde：`enum` + `#[serde(tag = "kind", rename_all = "camelCase")]` | 条件树 Java 类层次 + jackson 多态 → `enum TriggerCondition { Once, FixedInterval, Calendar, Event, SignalThreshold, TimeWindow, AllOf, AnyOf }`；动作同理。字段 camelCase 对齐 Java record accessor（为将来 JNI 面省转换）。**新库新格式**（不读 Java 旧库，已锁定）；schema 版本走 `PRAGMA user_version` + 顺序迁移函数（先例 10） |
| **D6** | feature 刀：`awareness-core` + `awareness-sqlite` | `awareness-core`：模型/求值/源/worker/information 端口（零 C 依赖）；`awareness-sqlite`：`dep:rusqlite` + `store/sqlite/` 树。两者进 `full` 闭包；`l0` 档**不带**（常驻调度 + sqlite 均可裁），`l1` 起带全（对齐 `store-sqlite` 的档位分布） |
| **D7** | 时区：**实施期修正（T04）——引入 `chrono-tz`**（optional，随 `awareness-core` 刀，纯 Rust 无 C 依赖） | 原判「IANA 名字符串携带 + 固定 offset 降级」在实施中被证伪：`TimeWindowCondition.isWithin` 与日历 next-fire 都走 `atZone(ZoneId)`，且 Java 测试（`CalendarScheduleTest`）显式覆盖 `America/New_York` 的 DST gap（跳过）/ overlap（取较早 offset）语义——无 tz 数据库无法对齐。`chrono_tz::Tz` 是 `ZoneId` 的忠实对应物（serde 序列化为 IANA 名）；l0 不带 awareness 刀，体积不受影响 |
| **D8** | 宿主端口：trait + core 内默认实现 | `ExecutionGateway` / `PermissionPolicy` / `TriggerObserver` / `EventSource` / `InformationCenterPort` 全部 trait；core 提供 `NoopExecutionGateway` / `AllowAllPermissionPolicy` / `NoopTriggerObserver` 默认实现（JNI 桥第二刀时由宿主注入替换）。T15 实施细化：`ExecutionGateway` 为 `#[async_trait]` 异步端口（Java 阻塞式 `execute` 由 worker 的 async 单步承载，`BaseDbStore` 先例；未检查异常 → `Result<_, AwarenessError>`，worker 把 `Err` 归一化为 `FAILED` 结果） |
| **D9** | 时钟注入：`Clock` trait | `trait Clock { fn now(&self) -> DateTime<Utc>; }`，测试平移 `MutableClock`。不依赖 `tokio::time` 的真实时钟做逻辑决策（对齐事实 5 的确定性原则）；仅 sleep 用 tokio 时间 |
| **D10** | 门禁：第六件 `tests/arch_awareness_layers.rs` | 照 `arch_memory_layers.rs`：黑名单 = 第 3 层+ + `session`/`context`/`memory` + `crate::jiuwen_` + `global_*` 端口；白名单 = `common`；断言不依赖 harness |

## 3. 模块映射

```
crates/core/src/awareness.rs            ← 门面（Layering 注释 + pub mod，照 memory.rs）
crates/core/src/awareness/
  errors.rs                             ← {TriggerStoreException, TriggerRevisionConflictException, …}.java
  information/                          ← 8 文件（Port/Capability/Event/Query/Subscription 模型）
  trigger/
    mod.rs                              ← TriggerRuntime + TriggerHealth（顶层 2 文件）
    model/                              ← 32 文件（条件 enum / 动作 enum / Definition / Run / 路由辅助）
    composite/                          ← 5 文件（CompositeConditionEvaluator / FactSet / SemanticValidator）
    cycle/                              ← 6 文件（DrivingCycleService / Signal+AggregateEdgeState）
    execution/                          ← 5 文件（Gateway / Context / Result / ResourceResolver / CancellationHandle）
    policy/                             ← 2 文件（PermissionPolicy / TriggerObserver）
    run/                                ← 2 文件（RetryPolicy / TriggerRunWorker）
    source/                             ← 11 文件（Time/ScheduledTime、SignalPolling、perception EventSource 族）
    store/                              ← 3 文件收敛（mod = TriggerStore port；异常并入 errors.rs）
    store/sqlite/                       ← 4 文件（SqliteTriggerStore / SqliteCodec / SqliteRuntimeLock）【awareness-sqlite 刀】
    validation/                         ← 1 文件（TriggerDefinitionValidator）
```

Java record 层次 → Rust 的映射原则：条件/动作多态 → `enum`；纯数据 record → `struct` + `derive(Clone, Debug, PartialEq, Serialize, Deserialize)`；`Optional<T>` → `Option<T>`；`Instant` → `DateTime<Utc>`；`Duration` → `chrono::Duration`。

## 4. 需「照搬 or 修正」的产品决策（不擅自修正，实施到对应阶段确认）

1. **DST 降级**（D7）：若 `CalendarSchedule` 的 next-fire 计算在 DST 切换点有偏差，**照 Java 现状平移**并在测试注释标记，不趁机实现完整 tz 策略
2. **misfire policy 不存在**：Java 版未实现（TODO 远期 #13），到点错过后由 `nextFireAt` 重算兜底——照搬
3. **扇出上限 16**：`CallbackEventSource` 默认 limit=16 魔数——保留同值，提为具名常量
4. **observer 事件在持久化之后发**：`TriggerRunWorker` 的顺序保证是语义（崩溃窗口内事件可能重放）——照搬并在 doc 注明
5. **非幂等动作不 retry**：`RetryPolicy` 与幂等性的耦合是产品语义——照搬

## 5. 测试映射原则

- 49 个 Java 测试文件 → 对应模块 `#[cfg(test)]` 单测（`crates/core/src/awareness/**` 同文件或 `tests/` 子目录，随仓内现有惯例）
- Mockito mock → 手写 stub struct（仓内无 mockall，不新增依赖）
- `MutableClock`（test/support）→ 平移为测试辅助类型
- sqlite 用例 → `#[cfg(all(test, feature = "awareness-sqlite"))]` + `tempfile`（对齐 `store_sqlite` 既有门控模式）
- 26 个 cockpit 场景 YAML（REST 契约 + SSE e2e）**不迁**：依赖 demo 宿主 HTTP 层，等 JNI 桥（第二刀）通后回补
- 迁移对齐口径：每个 Java 测试的断言语义逐条对应到 Rust 测试（改名不省略），已知语义差异（§4）在测试注释中标注

## 6. 不移植清单（Java 特有 / 非本变更范围）

- `expression/` 全包（9 文件，独立路线，另案决策）
- `SqliteCodec` 的 jackson `ObjectMapper`（换 `serde_json`）与 `OjwLogSupport`（换 `log`）
- jackson 多态类名序列化格式（D5 的新 tag 格式取而代之）
- demo 宿主层（`TriggerManagementController` / `DeliveryTriggerObserver` / `CockpitTriggerPermissionPolicy` / `ChineseNaturalTimeParser` / REST / 前端 / SSE）——BBP 仓内保留
- `eca-runtime` / `eca-runtime-service`（demo 层表达式轮询 ECA，另一条路线）
- JNI 桥（第二刀：`crates/bindings/jni` 的 awareness 面 + 上行回调）
