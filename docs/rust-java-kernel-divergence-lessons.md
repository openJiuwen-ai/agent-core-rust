# Rust 内核对齐 Java 内核：五类差异与教训

本文基于 2026-08-10 的两个 commit 总结，用于指导后续对齐工作与 code review。

| Commit | 范围 | 体量 |
|---|---|---|
| `b7905bf` | `crates/openjiuwen-core/**` | +6160 / -612（42 文件） |
| `c28c515` | `crates/openjiuwen-jni/**` + `Cargo.lock` | +5009 / -718（47 文件） |

基准：`Jiuwen-BBP/openjiuwen_src` + `openjiuwen_extension` 为**唯一**参照。

**风险排序：一 > 四 > 三 > 五 > 二**（按「能否被开发期测试拦住」排，不按代码量排）。

---

## 一、语言运行时模型差异

> 唯一一类**照抄 Java 就一定错**的差异。

### 问题

Java 大量用 `ThreadLocal` 承载调用链上下文。Rust 侧跑在 tokio work-stealing runtime 上，`.await` 之后 future 可能被偷到另一个 worker 线程，`thread_local!` 当场失效。

### 案例

`foundation/llm/model_call_id.rs` —— `ThreadLocal` 迁移到 per-round `task_local!`：

```rust
-thread_local! {
-    static CURRENT: RefCell<Option<String>> = const { RefCell::new(None) };
-}
+use crate::duplexagent::schema::react_round_context as rrc;
```

对外仍保留 Java 那套扁平的 `set` / `get` / `clear` API，内部状态挂在 `ReactRoundContext` 上。

同源案例：`jni_stream_callback.rs` 的 `ACTIVE_STREAM_CB_ID`。barge 场景下 turn-2 可能先于 turn-1 的 emitter 创建就 push 自己的 Guard，用 `stack.last()` 绑定会把 `reply-0` 错挂到 turn-2，因此必须靠 task_local 显式定位「本流」：

```rust
tokio::task_local! {
    pub static ACTIVE_STREAM_CB_ID: u64;
}
```

### 教训

- Java 语义的「同一线程」，Rust 对应物是**同一 task，不是同一线程**。
- 凡 Java 用 ThreadLocal 传上下文处，Rust 必须换成 `task_local!` 或显式参数传递。
- **只在并发 / 打断路径暴露**——单线程顺序测试永远测不出来。

### Review 检查项

- [ ] 新增 `thread_local!` 一律视为可疑，除非明确论证不跨 `.await`
- [ ] 跨 `.await` 读取的上下文，确认承载于 task_local 或显式参数
- [ ] 涉及上下文的改动，补一条 barge / 并发场景的验证

---

## 二、跨 JNI 边界的状态丢失

> 代码量最大，但**最安全**——编译器和过桥失败会立刻报错。

### 问题

Java 内核里天然共享的对象引用（`context`、`session`、rail 的 writeback、barge 状态），一旦跨 JNI 就断了。Java 侧改了 `ctx.extra`，Rust 侧看不见；Rust 侧算出的 barge 决策，Java 侧不知道。

### 案例

`c28c515` 中 Java 侧 **+2717 / -125** —— 几乎全是新建过桥设施而非改逻辑：

| 新增文件 | 职责 |
|---|---|
| `ForwardingAgentSessionApi.java` | session 跨界转发 |
| `RailModelContext.java` | rail 侧 model context 往返 |
| `ModelCallInputsHydrator.java` | model 入参重建 |
| `ToolCallInputsNormalizer.java` | tool 入参归一化 |
| `JniBargeMirrorBridge.java` | barge 状态镜像 |
| `RemoteA2aStreamBridge.java` | A2A 流桥接 |
| `LiveToolColumnLivePush.java` | tool column 实时推送 |
| `JniMcpAsyncTaskResultSinkBridge.java` | MCP 异步结果回灌 |

Rust 侧对应物：`single_agent/rail_writeback.rs`（+555）、`duplexagent/delegation/barge_jvm_mirror.rs`。

### 教训

- 这**不是 bug 而是架构税**——单体 Java 内核不存在此问题。
- 解决路径只有两条：**显式往返**，或**建镜像**。没有第三条。
- 它解释了为什么 jni commit 体量比 core 还大。

### Review 检查项

- [ ] 任何一侧修改的可变状态，确认另一侧是否需要感知
- [ ] rail 的 `ctx.extra` 类改动，确认有回写通道（否则 seal 标记丢失会导致 rail 每轮重复触发）
- [ ] 过桥的 Map 结构确认不被 normalizer stringify（会击穿下游 `instanceof Map` 门槛）

---

## 三、序列化契约不对等

> 沉默且致命：错了不报错，只是字段绑不上。

### 问题

Rust 的 `type` 是关键字，字段只能写 `type_`，serde 默认按 `type_` 出线。Java 侧 Jackson 是**严格字段模式**，收到 `type_` 直接抛 `UnrecognizedPropertyException`。

### 案例

`MessageQueueConfig` / `RemoteClientConfig` / `RemoteAgentDescriptor` 三处：

```rust
-    #[serde(default = "default_mq_type")]
+    #[serde(rename = "type", default = "default_mq_type")]
```

**为什么之前没被测出来**——原有的 rust→rust roundtrip 测试用同一套 ident 读写，字段叫 `type_` 也照样绿：

```rust
// 这个测试在字段名错误时依然通过，因为读写用的是同一个 ident
let json = serde_json::to_string(&cfg).unwrap();
let back: RunnerConfig = serde_json::from_str(&json).unwrap();
```

本次补的断言直接盯**字面 wire key**：

```rust
assert!(v.get("type").is_some(), "top-level key must be `type`, got {v}");
assert!(v.get("type_").is_none(), "must not emit rust field name type_");
```

### 教训

- 跨语言契约**不能靠同语言 roundtrip 测试守**，必须断言字面 wire key。
- 同样适用于任何 Rust 关键字冲突字段：`type` / `match` / `move` / `ref` / `impl` / `fn` 等。

### 遗留风险

⚠️ 这 3 处 MQ / remote-client 改动**至今没有端到端验证**——demo 走 A2A 不走 MQ，该路径从未被跑到。

### Review 检查项

- [ ] 每个 `type_` / 关键字规避字段，确认带 `#[serde(rename = ...)]`
- [ ] 每个跨语言 struct，至少一条断言字面 key 的测试
- [ ] 不接受「rust roundtrip 绿了」作为跨语言契约的证据

---

## 四、协议状态机语义偏差

> 本次真正的 bug。形态是「Rust 多做了一步看似无害的防御性操作」。

### 问题

`crates/openjiuwen-jni/src/a2a_server_executor.rs` 无条件注册 deferred settle 槽位：

```rust
-    let _ = deferred_a2a_settle::register(task_id);
```

Java 的 `RunnerA2aAgentHandler.handleStream` 只做 `bindA2aTaskId` + `withDeferredA2aTaskId`，**从不开 settle 槽位**。

一个 pending 槽位是「稍后一定有人 `complete()` 它」的**承诺**。Java 只在三条守得住承诺的路径上开：

1. `ReactLoop.publishStagingAsBackgroundCompletion`（确实发出了 U*d）
2. `InFlightLocalToolInterruptRail`（`hadPlaceholder == true`）
3. MCP async-task rails

### 后果

Rust 无条件 register，把 `has_pending` 这道闸门废掉了。当本地 tool 早于 barge 扫描完成（`hadPlaceholder == false` → `[BARGE-REAL-T]` 分支，设计上不发布任何东西）：

- **Java**：走 `da skip await (no pending slot)`，立刻结算
- **Rust**：找到幽灵槽位、进入 `da await begin`，硬等满 **600 秒**

失败时间线（`run202608101246.log`）：

```
12:46:55.438  TOOL-CALL start   poi_search 陆家嘴 call_ac63ebd3
12:46:56.729  TOOL-CALL done                      ← tool 先完成
12:46:57.511  BARGE-PLACEHOLDER-SCAN              ← barge 晚 0.78s
12:46:57.512  [BARGE-REAL-T]                      → hadPlaceholder=false
12:46:57.701  [DEFERRED-SETTLE] da await begin  timeoutSec=600
12:56:57.703  [DEFERRED-SETTLE] da await empty/timeout   ← 10 分钟
```

三个用户可见表现全部由这一处派生：POI 不回 navi 栏目、结果不作为后台委派回来、SA 侧陈旧 placeholder 在后续扫描中复现为重复 navi 框。

修复后（`run202608101308.log`）：

```
13:09:31.429  [DEFERRED-SETTLE] da skip await (no pending slot)   ← 新增
13:09:31.429  [DEFERRED-SETTLE] da handoff-complete-fallback      ← 1ms
```

### 教训

- 这类 bug 形态是 **Rust 做了 Java 不做的事**。只读 Rust 代码完全看不出问题——防御性注册看着就是对的。
- **注释的错误比代码的错误更持久。** 原注释把 Java 行为写反了（"Java RunnerA2aAgentHandler: ... register so settle_deferred_a2a_handoff::complete has a pending slot"），它会让下一个人确信这是对的。
- 对齐时必须问：**Java 在什么条件下「不做」某件事**，而不只是「做什么」。

### Review 检查项

- [ ] 每个 `register` / `acquire` / `mark` 类操作，确认 Java 在同一位置也做
- [ ] 「承诺型」资源（pending slot、latch、future）确认每条注册路径都有对应的 complete 路径
- [ ] 注释里声称的 Java 行为，逐条回对基准源码

---

## 五、语义等价但实现分叉

> 逻辑最终对齐，但形态差很远，只能逐行对着 Java 读。

### 问题

Java 靠**对象身份和引用共享**隐式维持的不变量，Rust 要靠**显式 id 映射**重建。

### 案例

`in_flight_placeholder_service.rs`（+466）、`react_loop.rs`（+1000）。

barge 场景涉及五套 id 的 ownership：

| id | 含义 |
|---|---|
| `hostTaskId` | 宿主任务 |
| `callId` | tool 调用 |
| `streamCbId` | 流回调身份 |
| `streamTaskId` | React task |
| `replyId` | 回复归属 |

Java 里这些多数是对象引用直接比较；Rust 必须建 `HashMap` 路由表，且**绝不能用 `stack.last()` 兜底**（barge 场景会把 turn-1 偷到 turn-2）。

`ReplyStreamRouter::remove` 必须按身份移除而非盲 `pop()`——barge 的结束顺序与开始顺序可能相反。

### 教训

- 这类差异**无法自动化检测**，只能逐行比对基准。
- 显式 id 路由表要配套单测覆盖「乱序结束」「新流不偷旧流」等 barge 语义。

### Review 检查项

- [ ] 涉及归属判定处，确认不存在 `last()` / `pop()` 类隐式兜底
- [ ] 移除操作按身份而非位置
- [ ] barge 乱序场景有单测

---

## 方法论小结

**本次最有效的做法**：把 `openjiuwen_src` / `openjiuwen_extension` 当作唯一基准**逐行比对**，特别关注「Java 在什么条件下**不做**某件事」。

本次 bug 恰恰是 Rust 做了 Java 不做的事——这种「多做」在只读 Rust 代码时完全看不出问题，只有对着 Java 才发现闸门被架空了。

**测试策略**：

| 差异类型 | 能被什么拦住 |
|---|---|
| 一、运行时模型 | ❌ 单测拦不住，需并发/打断场景验证 |
| 二、JNI 状态丢失 | ✅ 编译器 / 过桥失败立即报错 |
| 三、序列化契约 | ⚠️ 需断言字面 wire key 的专项测试 |
| 四、状态机语义 | ⚠️ 需端到端日志比对 |
| 五、实现分叉 | ⚠️ 需人工逐行比对 + barge 单测 |

---

## 遗留缺口

以下两项**尚未验证**，后续接手需注意：

1. **navi 侧 `hadPlaceholder == true` 分支未验证。** 两次测试均命中 `false`（tool 早于 barge 完成）。复现需在 `poi_search` 启动后约 1 秒内打断。
2. **3 处 MQ / remote-client `type_` 重命名未端到端验证。** 仅有单测覆盖，真实链路（demo 走 A2A 不走 MQ）从未跑到。

## 其他注意事项

- **`b7905bf` 单独 checkout 编译不过**：core 改了 `execute_ability` trait 签名，jni 侧 impl 要到 `c28c515` 才跟上。这是按 crate 拆分 commit 的固有代价，bisect 到该步需留意。
- **core 单测在并行下 flaky**（既存静态状态隔离缺陷，非本次引入）。验证请用 `--test-threads=1`：
  ```
  cargo test -p openjiuwen-core --lib -- --test-threads=1
  ```
  基线：2479 passed / 0 failed / 11 ignored。
