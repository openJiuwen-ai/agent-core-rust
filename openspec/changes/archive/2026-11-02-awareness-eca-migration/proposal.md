# Proposal: awareness-eca-migration

## Why

`crates/core/src` 目前**没有任何 awareness 能力**：`lib.rs` 零声明、全仓 grep 零结果、`docs/api/public-api.html` 中 awareness 条目全部标注「—（Rust 侧无对应）」。`crates/core/src/jiuwen-awareness` 子模块登记（pinned `ffa0a55`）本机凭据不可访问（HTTPS 账号 `lili0088` 无权限、SSH key 被拒），且 workspace 构建本就不依赖子模块——往子模块仓迁需要先解决访问权限与仓内容核实，路径不通。

与此同时，`Jiuwen-BBP` 仓 `openjiuwen_extension` 已有**生产验证过的 Java 实现**：

- 结构化条件版 ECA（Event-Condition-Action）完整闭环：事件到达 → `materializeEvent` 四路径匹配（单事件含时间窗/信号守卫、N 事件 AllOf、纯信号复合、混合 event+signal）→ `TriggerRun` → worker（retry/lease/fencing）→ 执行网关
- 多条件主动触发（「晚上 8 点之后，上车打开空调」）第一阶段闭环（BBP `docs/multi-condition-proactive-trigger-design.md` §11.1–11.8 全部完成）
- BBP `docs/awareness-trigger-runtime-todo.md` 远期 #18 明确「TriggerRuntime Rust 薄壳：JNI 转发壳替换」为既定方向
- cockpit 场景测试：表达式 11 个 + trigger 15 个 YAML（REST 契约 + SSE e2e）已跑通

core 侧（Rust）缺这块能力意味着车机主动服务、定时任务、感知触发在 Rust core 上无从构建。

## What Changes

把 BBP awareness 的**结构化条件版 ECA**（`information` + `trigger` 两个包）迁移到 `crates/core/src/awareness/`，作为**第 2 层领域私有层**新成员（与 `session` / `context` / `memory` 并列的第四个自包含领域引擎）。

### 谱系（与 graph-workflow-rust-native 的关键差异：无 Python 原版）

| | 位置 | 规模 |
|---|---|---|
| **Java（实现来源，唯一）** | `Jiuwen-BBP/openjiuwen_extension/.../awareness/{information,trigger}` | 79 文件 / 7068 行主代码 + 49 文件 / 8608 行测试 |
| Rust（目标） | `crates/core/src/awareness/` | 预估 5500–8000 行主代码 + 6000–8000 行测试 |

awareness 是 BBP 原生的 Java 设计（非 Python 迁移产物），**以 Java 为唯一基准**，无交叉验证源。

### 范围

**做**：

- `information/`（8 文件）：信息中心端口（`InformationCenterPort` / capabilities / query / subscribe + 事件模型）
- `trigger/`（71 文件）：条件树模型（Once / FixedInterval / Calendar[Daily/Weekly/Monthly/Yearly] / Event / SignalThreshold / TimeWindow / AllOf / AnyOf）、动作模型（Agent / Tool / ActionPlan / Routed）、组合求值器、驾驶周期服务、执行网关、权限策略、`TriggerRunWorker`（retry/lease/fencing）、时间/信号/感知三类源、`TriggerStore` port + SQLite 实现（sentinel 行锁 + 乐观锁 revision + stale-lock 自动恢复）、校验器、`TriggerRuntime` 生命周期编排
- 测试对齐：49 个 Java 测试 → Rust 单测（Mockito stub → 手写 trait stub，sqlite 用例挂 feature 门控 + tempfile）
- 工程配套：规则文档 §2/§4 加行、`lib.rs` 声明、第六件 arch 门禁 `arch_awareness_layers.rs`、feature 刀 `awareness-core` / `awareness-sqlite`（进 `full` 闭包）、feature-matrix 验证、check-coding 清单

**不做**（已与用户确认锁定）：

1. **`expression/` 包不迁**（9 文件 / 1393 行）——与 trigger 零耦合，属自由表达式路线，结构化 ECA 不依赖它；`ExpressionEngine` 的公开 API 缺口保留标注，后续另行决策
2. **JNI 桥不做**（第二刀）——`ExecutionGateway` / `TriggerObserver` / `PermissionPolicy` 等宿主端口先落 core 内 no-op/内存默认实现
3. **不读 Java 旧库**——`trigger-runtime.db` 格式不兼容，Rust 侧 serde enum 自由设计 tag，新库新格式
4. **REST / 前端 / SSE demo 层不迁**——`TriggerManagementController`、`DeliveryTriggerObserver`、`CockpitTriggerPermissionPolicy` 等宿主实现留在 BBP；26 个场景 YAML 契约测试依赖 demo HTTP 层，第一阶段不迁（等 JNI 桥通后回补 e2e）

### 已锁定的决策

| # | 决策 | 结论 |
|---|---|---|
| 1 | 落点 | `crate::awareness`，第 2 层（`jiuwen-awareness` 子模块登记原样保留，复刻 `crate::memory` vs `src/jiuwen-memory` 并存先例） |
| 2 | SQLite 兼容 | 不读 Java 旧库，新格式 |
| 3 | JNI | 第一刀不做，端口给默认实现 |
| 4 | feature 刀 | 两刀 `awareness-core` / `awareness-sqlite`（对齐 `store-core` / `store-sqlite` 先例，`awareness-sqlite` 挂 `dep:rusqlite`） |

### 新增依赖：零

`log` / `serde_json` / `rusqlite`（optional，复用 `store-sqlite` 的既有 dep）/ `chrono` / `tokio` 全部已在 workspace。Java 侧外部依赖仅 slf4j + jackson（1 处）+ `OjwLogSupport`（1 处），awareness 自包含度高。

## Impact

| 项 | 影响 |
|---|---|
| 规则文档 `.claude/rules/...structure-rules.md` | §2 层表 + §4 速查表加 `awareness` 行（允许：第 1 层全部 + common；禁：第 3 层及以上、同层互引）——**规则先行，先于代码**（§7.3） |
| `lib.rs` | `pub mod awareness` + 分层注释补行 |
| arch 门禁 | 新增第六件 `tests/arch_awareness_layers.rs`（照 `arch_memory_layers.rs` 模式） |
| `Cargo.toml` | 两个新 feature 进 `full` 闭包；`feature-matrix.sh --quick` 机器断言验证 |
| `AGENTS.md` | core 行能力描述更新（awareness 入列） |
| 测试基线 | `cargo test -p openjiuwen-core` 新增 awareness 单测族（sqlite 用例 `#[cfg(all(test, feature = "awareness-sqlite"))]` 门控） |
| BBP 仓 | **零改动**（只读来源） |

## 依赖方向（定义时放对位置）

```
awareness → common / store 门面类型（如需）/ 外部 crate（log, serde_json, rusqlite*, chrono, tokio）
awareness ↛ session / context / memory（同层互不引用）
awareness ↛ 第 3 层及以上（controller / workflow / runner / ...）
下游消费者：将来只有 runner / FFI 桥（自上而下，方向正确）
```

awareness 对第 1 层的实际需求极小（主要是 `common` 的异常/tag 体系对齐），sqlite 表为领域强相关 schema，**不下沉 `crate::store`**（对齐 `single_agent/runtime/store.rs` 的 `SqliteSessionStore` 先例：领域表在领域模块内 + rusqlite 门控）。
