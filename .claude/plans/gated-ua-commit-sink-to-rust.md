# Rust/Java 边界迁移:GatedToolCallRegistry + UaCommitHelper 整套下沉

## 目标(用户要求)

把 `GatedToolCallRegistry`/`UaCommitHelper` 及其 gated 一簇的**全部行为逻辑**迁入 Rust,
JNI 层只做跨语言数据传递(JSON/原始值序列化过界),不承载业务判断。
Java shell 里与 Rust 重复的纯 Java 实现**删除/改薄**,不再维护第二份逻辑。
同一 Rust 行为后续可被 Python(py)/ArkTS 桥复用。

## 结论(先明确:不是"补实现",是"改薄 + 删重复")

Rust 侧同功能模块**已经存在且带单测**,工作中心是「删 Java 副本逻辑 + 加 JNI 薄桥」:

| 能力 | Rust 现有(真源) | Java shell 现状 | 处理 |
|---|---|---|---|
| GatedToolCallRegistry | `schema/gated.rs`(`default_registry()` 进程级) | `GatedToolCallRegistry.java`(224 行,`ConcurrentHashMap`,纯逻辑) | **删逻辑,改 native 委托** |
| GatedToolCall / Status | `gated.rs`(serde 字段 + `with_status`/`is_*`) | `GatedToolCall.java` / `GatedToolCallStatus.java` | 数据类;跨 JNI 用 JSON 过界,Java 只留薄字段 |
| GatedToolCallKeys | `gated.rs::GatedToolCallKeys` + `duplex_gated_tool_keys.rs` | `GatedToolCallKeys.java`(145 行常量) | 常量;保留 Java 常量面(纯常量无逻辑可比),方法逻辑走 Rust |
| SyntheticTaContent | `synthetic_ta_content.rs`(`InFlightPlaceholderContent`) | `SyntheticTaContent.java`(17 行 record) | 数据 record;保留(无逻辑) |
| InFlightSyntheticTaFormatter | `synthetic_ta_content.rs`(`InFlightSyntheticTaFormatter` trait + default) | `InFlightSyntheticTaFormatter.java`(37 行) | 删 Java 默认实现逻辑,改 native 委托 |
| InFlightDelegationKeys | Rust? 需补(常量簇) | `InFlightDelegationKeys.java`(65 行常量) | 常量;补 Rust 常量簇镜像 |
| MessageStamper | `message_stamper.rs`(函数面与 Java 完全对应) | `MessageStamper.java`(346 行) | **删 Java 实现,改 native 委托**(或改为调 native) |
| MessageMetadataKeys | `keys.rs` | `MessageMetadataKeys.java`(32 行常量) | 常量;保留 |
| UaCommitHelper | `ua_commit_helper.rs`(commit_ua/ta/bg 四个入口 + persist) | `UaCommitHelper.java`(296 行) | **删逻辑,改 native 委托** |
| GatedToolBargeCancelSupport(缺) | 需在 Rust 新增编排 | 缺 | Rust 实现编排;Java 只留 nested 类型签名 + 调 native |
| GatedToolCancelTaFormatter / GatedCancelSide / BargeGatedCancelHook(缺) | 需 Rust 常量/formatter 逻辑 | 缺 | 接口/enum;Java 留签名,Rust 出默认 formatter |
| ModelContext / ContextEngine | `context_engine/context.rs` | `JniModelContext` + `JniContextEngine` 已 bridge | **已下沉,不动** |

关键:context 桥已打通(`JniModelContext` 持有 Rust `ModelContext` 句柄),所以
`UaCommitHelper`/`hasToolResponse` 可直接操作 Rust 消息缓冲,无需把 Java `ModelContext`
逻辑搬回 Rust —— 这正是"行为真源在 Rust"落到实处的抓手。

## 边界设计(跨语言只传数据)

- **`ModelContext`**:既有 `contextHandle`(String)标识,不做对象传递。
- **`GatedToolCall`**:过 JNI 时序列化为 JSON 字符串;Rust 侧 `GatedToolCall` 已
  `Serialize/Deserialize`。
- **`Session`**:只传 `sessionId` 字符串(Rust registry/上下文按 sessionId 查)。
- **`ContextEngine`**:`getContext(contextId, sessionId)` 返回 contextHandle(String)。
- **`GatedToolCallRegistry` 静态方法** 全部保留 Java 签名(参数对象),内部把
  `Session`→`sessionId`、`GatedToolCall`→JSON 后调 native,返回经 native 换算回 Java。

## 新增 native 面(Rust 侧,`openjiuwen-jni`)

新建 `src/jni_gated_tool.rs` + `src/jni_ua_commit.rs`,在 `JNI_OnLoad` 注册。函数名按
`SchemaMethodDescriptor` 约定。核心函数:

- registry:`nativeGatedPark` / `nativeGatedApprove` / `nativeGatedMarkBackground` /
  `nativeGatedComplete` / `nativeGatedGet` / `nativeGatedListResumable` /
  `nativeGatedListResumableBySessionId` / `nativeGatedClearSession` /
  `nativeGatedHasWaitingForHost` / `nativeGatedListWaitingForHost` /
  `nativeGatedListApprovedForHost` / `nativeGatedIsGated/IsWaiting/IsApproved/MayExecute`
- barge-cancel 编排:`nativeGatedBargeCancelOnNewUserTurn(contextHandle, sessionId, newUserQuery, ...)`
  —— 一次调用在 Rust 里完成 `listResumableBySessionId` → 逐条 `closeCallWithCancelMock`
  (调 `commitTaPair` + `completeBySessionId`)→ 返回 `closedDa/closedSa`/bool,
  完全对齐现有 Java 编排。
- ua commit:`nativeUaCommitTaPair(contextHandle, toolMessagesJson, assistantJson, taskId, round)` /
  `nativeUaCommitUaPair(...)` / bg 两入口 / `hasToolResponse` / `explicitCallsFromMaps`。
- `GatedToolBargeCancelSupport` 的 `CancelTaFormatter`/`Handler` 默认实现逻辑进驻 Rust,
  Java 侧 `GatedToolCancelTaFormatter.DEFAULT` 改为调 native(或直接让 barge-cancel
  编排函数用 Rust 默认 formatter,Java 不再自定义)。

## 改动清单(Java shell `openjiuwen-jni/java/...`)

1. `schema/GatedToolCallRegistry.java` — 换成 native 委托静态方法;删 `ConcurrentHashMap` 与
   park/approve/... 的 Java 逻辑。
2. `schema/GatedToolCall.java` / `GatedToolCallStatus.java` — 数据类精简;若 registry
   native 用 JSON 对象,则这两个类保留字段/getter 即可(无行为)。
3. `schema/MessageStamper.java` — 删实现,改为调 `JniMessageStamper` native(全部方法)。
4. `ua/UaCommitHelper.java` — 删实现,改为调 `JniUaCommit` native。
5. 新增 4 个缺失类(签名保持 extension 一致):`GatedToolBargeCancelSupport.java`
   (nested `Side`/`CancelTaFormatter`/`Handler`/`ExplicitCancelCall` +
   静态方法全 native 委托)、`GatedToolCancelTaFormatter.java`、`GatedCancelSide.java`、
   `BargeGatedCancelHook.java`。
6. `schema/InFlightSyntheticTaFormatter.java` — 默认实现改 native(或删,由 Rust 默认 formatter 提供)。
7. 常量类(`GatedToolCallKeys`/`InFlightDelegationKeys`/`MessageMetadataKeys`)保留常量面;
   Rust 对应常量若有缺口,补镜像常量(Rust 已有 `GatedToolCallKeys`/`keys.rs`,需补
   `InFlightDelegationKeys` 对应)。

## 注意 / 兼容

- **公开签名不可变**:`agent-common`/demo 已编译引用这些类(如 `DemoGatedBargeCancelHandler`
  实现 `GatedToolBargeCancelSupport.Handler`,用 `closeAllResumableCalls`/
  `closeExplicitCalls`/`closeSingleCall`)。因此 Java 侧 **保留这些公共方法签名**,
  只替换 body 为 native 调用。不新增/改签名。
- **Java 模式不受影响**:切回 `agent-core-java` 时用的是 extension 里的原版实现,
  不触碰。本改动只在 `openjiuwen-jni/java`(rust jar)。
- **行为一致性**:Rust `commit_ta_pair` 用 `stamp_background_completion_list`(而非
  Java `MessageStamper.stamp`),需确认等价(role/metadata 的 task/round stamping)。
  若不等价,以 Java 金标为准补 Rust(bug 修复级别,不改 Java)。

## 验证

1. `cargo test -p openjiuwen-core` 相关模块(gated/ua_commit/message_stamper)全绿。
2. `mvn -pl openjiuwen-jni -DskipTests package` 打 rust jar,确认 java 编译无错。
3. `mvn install` 该 jar,`switch-agent-core.sh rust`,`compile` agent-common —— **原编译错必须消失**。
4. demo 跑 barge 打断,用既有 `[BARGE-ATTR]` + `CHAT-STREAM-EVENTS` 日志核对该走向
   与 java 内核一致;若有 `StickyGatedResumeScheduler`/`PendingGatedToolResumeStore` 状态,
   验证取消后 stop pending、关闭 SA/DA 缓冲。
5. `switch-agent-core.sh java` 回归不破坏。

## PR 范围 / 阶段建议

本任务跨 Rust core + openjiuwen-jni + demo 依赖三层。建议按「先 registry + ua_commit
下沉、再 barge-cancel 编排」分两步,每步后跑 `cargo test` + `mvn package` 验证,
避免一次性改动过大。第一步若只想解编译错,可先让 Java facade native 委托 + registry
下沉,即覆盖 DemoGatedBargeCancelHandler 编译与运行路径。
