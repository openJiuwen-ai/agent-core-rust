# Proposal: core-rust-sink

## Why

`agent-core-rust` 的 `com.openjiuwen.core` 包(9 个模块 ~45k 行 java)当前是 Stage 1 从 cockpit 迁移的**纯 java 实现混合少量 rust JNI 桥接**:仅 9 个核心入口类(`Controller`/`Runner`/`ContextEngine`/`AgentSession`/`TaskScheduler`/`EventQueue`/`SysOperation`/`AgentSessionApi`/`AssistantMessageChunk`)通过 native 方法下沉 rust,其余 ~340 个类仍是 java 核心逻辑(`ReactLoop`/`AbilityManager`/`delegation`/`tool`/`rail`/`stream` 等)。而 rust 仓 `crates/openjiuwen-core/src` 已有 ~28k 行实现(`context_engine` 4661 / `foundation` 3628 / `session` 3447 / `runner` 2806 / `single_agent` 2337 / `controller` 2409 / `extension` 4663 / `sys_operation` 473 / `common` 625),与 java **双实现并存**。

这与 "agent-core-rust = rust 核心 + java 薄接口" 的目标矛盾:java 侧保留大量核心逻辑,rust 侧已有对应实现却未通过 JNI 暴露给 java 调用。下沉 core 到 rust 可:消除双实现、**全部 java 能力(含 demo 当前未用的)收敛到 rust 作为唯一来源**、降低 jar 维护面、为后续 `com.openjiuwen.extensions` 下沉铺路(extensions 依赖 core)。

**约束**(用户明确):
- **不修改 `openjiuwen_demo`**;`openjiuwen-jni` 保留 demo/extensions 用的 core 类的**类名/包名/方法签名/字段不变**,改为 java 薄接口(public API 保留,方法体调 native)。
- **全部 java 能力下沉 rust**(用户决策,通用原则):openjiuwen-jni 内全部 java 逻辑能力(含 demo 当前未用的)都要下沉 rust,rust 成为能力唯一来源。demo/extensions 用的类保留 java 薄接口;demo/extensions 都不用的类 java 可不留(删)。POJO 数据类(schema 消息类等)保留 java(数据契约),但其逻辑方法下沉。**此原则适用于所有模块**(foundation/llm、foundation/tool、context、session、controller、runner、singleagent 等)。
- `sysop`/`workflow`:保留 java 薄壳(用户之前决策:不全删,便于 extensions 依赖与回退)。
- 本 proposal 只涉及 `agent-core-rust` 仓修改;`jiuwen-bbp`(`openjiuwen_extension`/`openjiuwen_src`)只读参考,不改(extensions 用到的 core 类必须保留 java 接口,否则 extensions 编译失败)。

## What Changes

### 下沉模式

参考已有 9 个 native 类(`JniRunner`/`JniController`/`JniContextEngine` bridge 模式):java 类保留 public API(方法签名/字段不变),方法体改调 native(rust 实现),通过 JNI bridge 类(`crates/openjiuwen-jni/src/jni_*.rs`)。POJO/数据类(如 `llm.schema` 消息类 `AssistantMessage`/`UserMessage`/`ToolCall`)**保留 java**(用户决策:不下沉 native,rust 侧通过 JNI 转换 java POJO <-> rust struct,见 design.md R-3)。

### 下沉顺序(依赖底层先 + 循环依赖协调 + demo 用类保留接口)

基于 core 模块依赖矩阵 + rust 仓已有实现 + demo 用类分布,分 6 阶段:

| 阶段 | 模块 | 已 native | demo 用 | java 行数 | rust 行数 | 依赖 |
|------|------|-----------|---------|-----------|-----------|------|
| 1 | common + foundation(llm + tool) | 1 | 30 | 13724 | 4253 | foundation 被 context(38)/controller(55)/singleagent(45) 大依赖,先下沉 |
| 2 | session + context + sysop + workflow | 4 | 13 | 8980 | 8581 | context 依赖 foundation(38)已 rust,下沉顺 |
| 3 | controller | 3 | 26 | 11748 | 2409 | 编排核心,循环 singleagent |
| 4 | runner | 1 | 6 | 1890 | 2806 | 执行 |
| 5 | singleagent | 0 | 30 | 8811 | 2337 | 最上层,循环 controller/foundation |
| 6 | 验证 + 清理 | - | - | - | - | 全量 e2e |

> **顺序调整依据**(用户决策):`context` 依赖 `foundation` 38 处(最大跨模块依赖),先下沉 `foundation` 可让 `context` 阶段 2 下沉时直接用 rust foundation,避免 38 处 JNI 回调 java foundation。`foundation` 虽依赖 `controller`(13)/`singleagent`(15)(循环,阶段 3/5 未下沉),但依赖数(13/15)远小于 `context` 依赖 `foundation`(38),净收益为正。循环依赖的接口解耦方案见 `design.md`。

### 循环依赖处理

依赖矩阵显示 3 组循环:
- `controller` ↔ `singleagent`(61/40 import)
- `foundation` ↔ `controller`(55/13)
- `foundation` ↔ `singleagent`(45/15)

处理策略:
- `foundation` 被 `context`(38)/`controller`(55)/`singleagent`(45) 多模块大依赖,**阶段 1 先下沉**(被依赖多的底层先);`context` 阶段 2 下沉时直接用 rust foundation(解 38 依赖)。`foundation` 自身依赖 `controller`(13)/`singleagent`(15)(循环,阶段 3/5 未下沉),通过 rust trait 抽象 + java JNI 回调解耦(见 design.md R-1)。
- `controller`/`singleagent` 循环:阶段 3 先下沉 `controller` 核心(`Controller` 已 native),`singleagent` 依赖 controller 的 java 接口;阶段 5 最后下沉 `singleagent`。
- 循环模块的类保留 java 接口(public API),内部 native,循环通过接口解耦(java 接口稳定,rust 实现可互调)。

### 每阶段验证

rust 实现 + java native 桥接 + `mvn clean install -DskipTests`(rust jar 重建) + `mvn Jiuwen-BBP rust mode` + e2e smoke(不破坏 demo,navi POI 6/6 基线)。

## Capabilities

### New Capabilities

- `core-rust-sink`: `com.openjiuwen.core` 各模块核心逻辑下沉 rust native,java 保留 demo 消费的 105 类薄接口,分 6 阶段按依赖顺序执行;每阶段 rust 实现 + JNI bridge + java 薄接口化 + e2e 验证。

### Modified Capabilities

- `mirror-class-api-alignment`: core 镜像类从纯 java 实现转为 java 薄接口(public API 不变,内部 native),与 `openjiuwen_src` 契约对齐方向不变(镜像类匹配 src 契约,src 不改)。

## Impact

- **agent-core-rust**(本仓唯一改动):
  - `crates/openjiuwen-core/src/`:补全各模块 rust 实现(已有 ~28k 行基础,补 java 侧未桥接的核心逻辑)
  - `crates/openjiuwen-jni/src/`:新增/扩展 JNI bridge(`JniCommon`/`JniFoundation`/`JniSingleAgent` 等,参考已有 `JniRunner`/`JniController`)
  - `crates/openjiuwen-jni/java/com/openjiuwen/core/`:~340 个 java 类从纯实现改薄接口(保留 demo 105 类 public API);demo 不用的类(`sysop` 23 / `workflow` 2)保留 java 薄壳(不删,public API 委托 rust)
- **不在范围**:
  - `openjiuwen_demo`(不修改,仅 e2e 验证)
  - `com.openjiuwen.extensions`(依赖 core,core 下沉完成后独立 proposal)
  - `jiuwen-bbp` 仓(`openjiuwen_extension`/`openjiuwen_src` 只读参考,不改)
- **风险**:
  - 循环依赖(`controller`↔`singleagent`/`foundation`↔`controller`/`singleagent`)需接口解耦,下沉顺序错误会卡住
  - POJO 数据类(`foundation/llm/schema` 消息类)**保留 java**(用户决策),rust 侧需 JNI 转换 java POJO <-> rust struct,转换正确性是风险点(见 design.md 关键风险 R-3)
  - 每阶段 e2e 不破坏 demo(navi POI / carcontrol / 跨领域并行基线)
  - rust 仓已有实现可能与 java 行为有细微差异(如 ReactLoop relay-raw-chunks 重构),下沉时需对齐

## 依赖矩阵参考

```
模块\依赖      common  context  controller  foundation  runner  session  singleagent  sysop  workflow
common         -       .        .           .           .       .        .            .      .
context        .       -        2           38          .       2        .            4      .
controller     30      21       -           55          .       35       61           .      .
foundation     20      .        13          -           .       11       15           .      .
runner         4       1        .           8           -       3        4            2      .
session        18      .        .           .           .       -        .            .      3
singleagent    22      11       40          45          8       45       -            .      2
sysop          3       .        .           1           .       .        .            -      .
workflow       2       .        .           1           .       1        .            .      -
```

(行=模块,列=依赖的模块,数字=import 数;`controller`↔`singleagent`/`foundation`↔`controller`/`singleagent` 循环)
