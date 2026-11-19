# 跨 .so Rail 桥实施方案（memory AAR × core AAR，方案 A）

> 背景：Jiuwen-BBP 的 `mock_services/memory_context_demo` 已把记忆数据面完全迁移到
> memory-core-rust AAR（宿主存储模式：`LongTermMemory.builder().model(...).storage(adapter, ...)`，
> 数据落宿主自定义表），ReActAgent 使用 jiuwencore-rust-cockipt AAR。demo 当前用
> DemoAgent 手动三步流（invoke 前 searchMemory 拼 query → invoke → 异步 addMessages）编排记忆，
> 失去了旧版 `new ReActAgentMemoryRail(memory, scope, config)` + `agent.registerRail(rail)` 的
> 正统挂载体验（该体验记载于本仓库根目录 MEMORY_PORT_PLAN.md）。
>
> 目标：在 jiuwen-core 侧实现"跨 .so Arc 桥"，恢复正统 rail 挂载；同时保持记忆功能
> 完全由 memory AAR 提供（引擎/抽取/检索/宿主存储），core AAR 仅贡献通用执行设施
> （ReActAgent、rail 分发机制）。旧 Java 记忆路径（`com.openjiuwen.core.memory.*`）
> 为死代码，本方案不动它。

## 1. 已核实的现状事实

### 1.1 旧 rail 链路（要对齐的金标准）

- Java 侧 `crates/ffi/jni/java/com/openjiuwen/core/singleagent/rail/ReActAgentMemoryRail.java`：
  `final class ... extends AgentRail implements NativeRailBinding`，构造签名绑死旧引擎类型
  `com.openjiuwen.core.memory.LongTermMemory`；`attach(agentInstanceId)` 经
  `JniReActAgentMemoryRail.attach(..., memory.nativeHandle(), configJson)` 走 JNI。
- Rust 侧 `crates/ffi/jni/src/react_memory_rail.rs`：`install_rail()` 把 Rust 版
  `openjiuwen_core::agents::ReActAgentMemoryRail` 注册进 Rust agent（经
  `get_react_agent_instance(instance_id)` 定位 agent），用 `MemoryMetadata`（按 agent_key）
  记账 rail 指针与 attachment_id，支持重复 attach 时替换旧 rail。
- 行为实现 `crates/core/src/agent_base/rail/builtin/react_agent_memory_rail.rs`：
  - **BeforeInvoke**：`recall()` 按 `(user_id, scope_id)` 检索（query 取 `ctx.invocation.query`，
    user_id 取 `query_payload["user_id"]`），结果存入 invocation state。
  - **BeforeModelCall**：`inject_prompt()` 以**独立 system 消息**注入，带防注入边界标记
    （`neutralize_boundary` 防记忆文本闭合/嵌套边界），metadata 含 `ATTACHMENT_KEY=scope_id`
    与 `rail_transient=true`，插在最后一条 system 消息之后；重复 invoke 先 retain 清除旧注入。
  - **invoke 完成后**：`commit_result()` 从 result 提取 answer，`schedule_write()` **异步**
    LLM 抽取写入（`write_started` 保证每次 invoke 只写一次）；`wait_for_memory()` 等待落库。
  - 未配 embedding 时降级纯变量模式；`(user_id, scope_id)` 隔离记忆。

### 2.2 新 memory AAR 与缺口

- `crates/ffi/jni-memory`：Java 门面 `com.openjiuwen.memory.LongTermMemory` 持有
  `memory_id`（UUID 字符串），对应 `libjiuwen_memory_jni.so` 内静态注册表
  `MEMORIES: HashMap<String, MemoryHandle>`（`src/long_term_memory.rs`）；
  `MemoryHandle { engine: Arc<openjiuwen_core::memory::long_term::LongTermMemory>, vector_enabled, secrets }`。
- `nativeHandle()` 返回 memory_id，javadoc 明确"返回供扩展 Rail 装配此记忆资源使用的
  不透明原生句柄"——**上游已预留 rail 装配钩子位，缺的只是桥**。
- 缺口：core jni crate 有自己的句柄注册表（`crate::long_term_memory::MemoryHandle`），
  其 attach 只认自己 .so 里的句柄。两个 ffi crate 都链接 openjiuwen-core crate
  （引擎是同一 Rust 类型），**但两次 AAR 构建可能取自不同 commit**——类型布局可能不一致，
  这正是必须做指纹校验的原因。
- BBP demo 侧注释亦证实："主线 AAR 的注册表在另一个 .so 里，互不可见"。

## 2. 方案设计

### 2.1 传递协议（核心）

```
com.openjiuwen.memory.LongTermMemory        (memory AAR, libjiuwen_memory_jni.so)
  │ nativeEnginePtr() ──JNI──► enginePtr(memory_id) -> jlong
  │        实现：get_memory(id).engine.clone() → Arc::into_raw
  ▼
jlong (裸 Arc 指针, 借用语义)
  │
  ▼ attachWithEnginePtr(agentInstanceId, attachmentId, scopeId, enginePtr, configJson)
crates/ffi/jni/src/react_memory_rail.rs     (core AAR)
  │  1) 指纹校验（见 2.2），不匹配 → 拒绝 attach（返回明确错误，绝不 UB）
  │  2) unsafe { Arc::from_raw(ptr) } → clone 给 rail 持有 → Arc::into_raw 归还
  │     （净效果：引用计数 +1 由 rail 的 clone 持有，借用本身守恒归还）
  │  3) 复用现有 install_rail / attach_memory 流程
  ▼
openjiuwen_core::agents::ReActAgentMemoryRail（Rust，零改动，行为 100% 对齐）
```

### 2.2 指纹校验（防 .so 错配 UB）

- 两个 ffi crate 各导出一个构建指纹符号（如 `openjiuwen_core_build_id()`，内容为
  openjiuwen-core crate 版本 + 来源 commit/构建哈希，经 build.rs 或 env 注入）。
- `attachWithEnginePtr` 先比对两侧指纹，一致才进入 from_raw；不一致返回 config_error
  （提示两 AAR 需同批构建）。
- 若注入机制成本过高，降级为版本字符串比对（弱保证，文档注明）。

### 2.3 所有权纪律（关键，防 double-free / UAF）

- `enginePtr` 为**借用语义**：每次导出 = `Arc::clone` 后 `into_raw`（计数 +1）；
  core 侧 `from_raw` 恢复 → `clone` 给 rail 长期持有 → 立即 `into_raw` 归还裸指针
  （计数守恒，裸指针一次性消费）。
- `LongTermMemory.close()`（Java destroy）语义不变：只清 memory .so 侧注册表；
  rail 持有的独立 Arc 引用不受影响（与新门面现有注释一致："已绑定的 Agent 持有独立
  引用，可继续使用"）。
- detach 走现有 remove_rail 路径，无需归还动作。

### 2.4 Java API（保持一行式体验）

- memory AAR：`LongTermMemory` 新增 `public synchronized long nativeEnginePtr()`
  （javadoc 注明仅限 rail 装配使用）。
- core AAR：`ReActAgentMemoryRail` 新增构造/attach 重载，接受新门面对象。
  **为避免 core→memory 的编译依赖**（两 AAR 各自独立分发），内部用反射调用
  `nativeEnginePtr()`（旧 `com.openjiuwen.core.memory.LongTermMemory` 仍走旧
  `nativeHandle()` 路径，按类型分派）。
- 向后兼容：旧构造/attach 一律不动。

### 2.5 元数据传递

`vector_enabled`（install_rail 需要）等元数据需随指针一起过 JNI：推荐
`enginePtr` JNI 返回 JSON `{"ptr": <jlong>, "vector_enabled": bool}`（或拆两个导出，
实施时定）。宿主存储模式 `register_engine` 恒 `vector_enabled=true`、secrets 为空。

## 3. 工程落点清单

1. `crates/ffi/jni-memory/src/long_term_memory.rs`：`enginePtr` JNI 导出 + 借用记账
2. `crates/ffi/jni-memory/src/lib.rs`：JNI 符号注册（按该 crate 现有模式）
3. `crates/ffi/jni-memory/java/com/openjiuwen/memory/LongTermMemory.java`：
   `nativeEnginePtr()` 声明 + javadoc
4. `crates/ffi/jni/src/react_memory_rail.rs`：`attachWithEnginePtr` + 指纹校验 +
   Arc 恢复/归还 + 复用 `install_rail`；Java 侧 `JniReActAgentMemoryRail` 对应声明
5. `crates/ffi/jni/java/com/openjiuwen/core/singleagent/rail/ReActAgentMemoryRail.java`：
   新构造/attach 重载（反射分派新旧门面类型）
6. 指纹符号导出：两 ffi crate 的 build.rs / lib.rs
7. （需复核）Java `NativeRailBinding` 装配路径中 agentInstanceId 的传递入口
   （旧链路已存在，新重载沿同一入口）

## 4. 待定决策点（已定稿，2026-11-19 实施前复核）

- **借用记账形式 → 侧表幂等记账**：memory .so 维护
  `BORROWS: HashMap<memory_id, usize>`；`engineInfo(id)` 首次调用 `clone+into_raw`
  记入侧表并返回指针，重复调用同 id 返回**同一指针**（不叠加计数）；
  `destroy(id)` 先 `from_raw+drop` 释放在册借用再移除句柄；core 侧 attach 用
  `from_raw → clone 给 rail → into_raw` 原样归还——一次借用可服务多次 attach
  （多 Agent 共享同一 memory），计数守恒。Java 竞态防护：rail 的 `attach()` 每次
  都重新反射调用 `nativeEngineInfo()`（不缓存指针），整个序列包在
  `synchronized (memory 对象)` 内与 `close()` 互斥；close 后 `requireOpen()` 先抛
  异常，悬垂指针不可能到达 JNI。
- **指纹注入机制 → build.rs 内容哈希，经 Java JSON 携带，不走 C 符号**：两个 ffi
  crate 各放一份**逐字节一致**的 build.rs，计算
  `sha256(workspace Cargo.toml + Cargo.lock + core/Cargo.toml + core/src/**.rs)`
  （按相对路径排序，路径与内容都参与），经 `cargo:rustc-env` 注入
  `env!("OPENJIUWEN_CORE_BUILD_ID")`，形如
  `<版本>-<target_os>-<target_arch>-<hash16>`。否决 dlsym/C 符号导出比对：两个
  .so 同名导出符号在 ELF 全局作用域有 interposition 歧义；build_id 放进 engineInfo
  JSON 由 Java 携带、core .so 侧比对，不一致返回 config_error。**指纹刻意不含
  ffi crate 的 feature 集合**——两 AAR 的 core feature 面故意不同（jni-memory 有
  store-net，cockipt_device 没有），纳入会恒拒绝；布局安全性由「LongTermMemory
  结构体字段无任何 feature 门控（memory 模块的 cfg 全为方法级/独立子模块级，已逐一
  核实）」背书，保证范围在代码注释中注明。sha2 0.10.9 已在 Cargo.lock（作
  build-dependency 零新增下载），无需降级为版本字符串比对。
- **Java 分派 → 反射（缓存 Method）+ duck-typing**：新构造
  `ReActAgentMemoryRail(Object memory, String scopeId, Map config)`：
  `instanceof com.openjiuwen.core.memory.LongTermMemory` 走旧 `nativeHandle()`
  路径；否则反射探测无参 `public String nativeEngineInfo()` → 新桥；都不匹配构造
  时抛 `IllegalArgumentException`。不用 MethodHandle（attach 每实例一次，非热
  路径），也不要求调用方传 long（保住一行式体验）。
- **`vector_enabled` 传递 → JSON 单次打包**：`nativeEngineInfo()` 一次返回
  `{"engine_ptr":"<十进制字符串>","vector_enabled":<bool>,"build_id":"...","core_version":"..."}`
  ——原子快照、无指针与元数据两次取值的窗口；`engine_ptr` 用十进制字符串杜绝
  任何中间层把 JSON 数字按 double 解析的精度歧义；rail 的 Java 代码对该 JSON
  **不透明传递**（只查 result_type），由 core .so Rust 侧解析。

### 4.1 实施期补充核实（新增事实）

- core AAR 的 Java API 档位裁剪（`JavaApiProfiles.java` + TSV）粒度为**整个
  .java 文件**：`ReActAgentMemoryRail.java` 与 `JniReActAgentMemoryRail.java`
  均已在 cockipt_device / cockipt_device_no-mcp / tiers 白名单内，新增方法**无需**
  改 TSV。
- memory AAR 的 Java 侧经 `mvn -o -Pandroid` 全量编译（无档位裁剪），新增方法
  无需改打包脚本。
- `LongTermMemory` 结构体字段经逐一核实无 feature 门控（memory 模块的 cfg 仅为
  方法级 store-sqlite 三处与独立子模块 plugin / memory-external 门控），跨
  feature 布局风险低，支撑「指纹不含 feature」的决策。

## 5. 验证计划

- **Rust 单元测试**（按两 crate 现有测试模式）：指针借用 roundtrip 计数守恒、
  指纹不匹配拒绝、attach/detach 幂等与重复 attach 替换。
- **Android 真机**（BBP demo 侧，后续独立 MR）：assemble 两个 AAR → demo 换 AAR
  （`app/libs` + `local.properties` 的 `jiuwenCoreAar`/`memoryCoreAar` 覆盖路径）→
  `assembly=rail|manual` 开关 A/B。
- **行为对齐断言**：注入为带边界标记的 system 消息（非拼 query）；invoke 返回后
  `waitForRails()` 等价旧 `waitForMemory`；记忆落宿主表 `demo_memory_kv`/`demo_memory_messages`。
- **已知行为漂移（预期内）**：注入格式从拼 query 变 system 消息，模型输出可能漂移，
  需真机回归；demo 系统提示词最后一段（"记忆已由宿主注入本轮问题"）需同步调整。
  `finish_reason=length` 偶发为 0.8B 模型长输入固有问题，与本次无关。

## 6. 约束

- 本方案**只改 jiuwen-core**；BBP demo 适配（换 AAR、assembly 开关、提示词调整、
  真机回归）是后续独立 MR。
- 工作区现有未跟踪文件（`DumpDb.java`、`Android-构建环境与SOP.md`）先 commit/stash
  隔离，勿混入功能提交；功能工作在新分支上进行。
- 提交规范 `feat:` / `fix:` / `chore:`；关键代码中文注释；每个逻辑改动一个 commit。
- Android 构建参照 `crates/ffi/jni-memory/build-android.sh`、
  `crates/ffi/jni/scripts/android/assemble-aar.sh` 及仓库内 Android SOP 文档。
- 旧 Java 记忆引擎（`com.openjiuwen.core.memory.*`）静态裁剪/deprecate 是独立上游议题，
  不混入本方案。

## 7. 否决的备选方案（存档）

- **B：JNI 回调桥**（rail 切点回调 Java，Java 再调 memory AAR）：需重定义协议、
  双向序列化，行为易与 Rust 版漂移，工程量大。
- **C：纯 Java rail**（core 加 Java 编排 rail）：无 Rust 改动，但注入退化为拼 query、
  `waitForRails` 语义对不上，未恢复正统体验。

## 8. 成功标准

BBP demo（后续 MR）能以如下方式跑通变量抽取 + 召回，且记忆数据全部经宿主 adapter
落宿主表：

```java
ReActAgentMemoryRail rail = new ReActAgentMemoryRail(memoryEngine, scopeId, memoryOptions);
react.registerRail(rail);
// ... react.invoke(...)
react.waitForRails();   // 等价旧 waitForMemory，异步抽取落库
```

## 9. 实施进度记录（2026-11-19 完成）

> 本章为实施完成记录：保留「双 tokio」根因知识与修正设计要点（代码模块文档
> 亦有同款说明），中断现场记录已压缩为完成态。

### 9.1 已提交（feat/rail-arc-bridge）

| commit | 内容 | 验证 |
|---|---|---|
| `8ce1f130` | docs: 方案文档 + 第 4 节决策定稿（4 个决策点全部定案，见第 4 节） | — |
| `d9597afc` | feat(ffi): 两 ffi crate 同构 build.rs 构建指纹（sha256 → `OPENJIUWEN_CORE_BUILD_ID`；刻意不含 feature 集合） | cargo check 通过 |
| `ae03c86f` | feat(jni-memory): `engineInfo(id)` JNI 导出——借用侧表幂等记账 + destroy 释放 + Java `nativeEngineInfo()` | cargo test 32/32；mvn compile |
| `5e89a972` | feat(jni): `attachWithEnginePtr` JNI（三道闸：解析快照→指纹比对→adopt 守恒归还）+ Java 反射重载 | cargo test 94/94；cockipt_device 档编译验证 |
| `1a4cfd48` | feat(core): 归属运行时钉扎代理——跨 .so 双 tokio 的模型/embedding 调用归位（含 jni-memory 三处创建点接线） | 见 9.5 |
| `b5f04b81` | fix(jni): Runner invoke/streaming 入口透传 query_payload（E2E 暴露的既有缺口：不传则记忆 rail 召回守卫静默失效） | 见 9.5 |
| `d8a514a7` | test(jni): 跨 .so 桥桌面端到端回归（双 native 库真实装配）+ rail 注入元数据单测 | 见 9.5 |

### 9.2 根因存档：双 tokio TLS 互不可见（方案盲点，实施中发现）

**根因**：memory AAR 与 core AAR 各自静态链接一份 openjiuwen-core，各内嵌一份
tokio。tokio 的"当前运行时"上下文存于 tokio 自身的 thread-local，两份副本互
不可见。跨 .so Arc 桥把引擎交给 core AAR 的 rail 后，rail 用自己的 runtime poll
引擎的异步方法；引擎内部网络调用（reqwest → tokio time / `Handle::current`）
走的是 memory AAR 那份 tokio，在 core 的 runtime 线程上查不到任何上下文 →
`Handle::current` 直接 panic。且该 panic 跨 .so 传播时属于 foreign exception，
任何 `catch_unwind` 都接不住（Windows 两份 std/panic_unwind 互不相认），进程
直接 abort（exit 0xC0000409）。桌面 E2E 的崩溃点在 `waitForRails()`（异步写
路径 schedule_write → add_messages_full → LLM 抽取 → reqwest），invoke 的
召回+注入路径（同步 store 实现）不崩——bisect 诊断证据见 wip 7566f8c1 时期的
`bridge-stages.log` 探针。Android 真机上 host model 回调（`spawn_blocking`）
与 HTTP embedding 同样依赖归属 tokio 上下文，**任何平台都须钉扎**。

**附带发现**：构建指纹机制在收尾时得到一次正面验证——改 core 源码后只重建
memory .dll 时，桥因两侧 `OPENJIUWEN_CORE_BUILD_ID` 不一致拒绝装配并给出
明确错误（"rebuild both AARs from the same commit"），无 UB。

### 9.3 修正设计 A2：归属运行时钉扎（runtime-pinned，已实施）

引擎创建时（正处于 memory .so 自己的 `block_on` 上下文内）把 `Model` 的底层
客户端与 embedding 包成钉扎代理：每次异步调用先 `Handle::spawn` 回**归属
运行时**（基于句柄派发，不依赖 thread-local），调用方拿 `JoinHandle` 再 await
（其 poll 不依赖任何运行时上下文）；流式接口改为 mpsc 泵；归属侧任务 panic 以
`JoinError` 归一为 `BaseError`，不再跨 .so 裸抛。

落点：
- `crates/core/src/models/model_clients/runtime_pinned.rs`——`RuntimePinnedModelClient`
- `crates/core/src/models/model.rs`——`Model::map_client` + `pin_client_to_current_runtime`
- `crates/core/src/store/embedding/runtime_pinned.rs`——`RuntimePinnedEmbedding`
  （经 `store.rs` 门面导出：`embedding` 模块为 `pub(crate)`）
- jni-memory 三处创建点接线：
  - `long_term_memory.rs` `create_memory`：`Model::new(...)?.pin_client_to_current_runtime()?`
  - `agent_memory.rs` `MemoryConfig::build`：`resolve_embedding()` 后包
    `RuntimePinnedEmbedding`（host 回调与 HTTP 同理）
  - `host_storage.rs` `create_with_storage`：`Model::new` 与
    `resolve_options_embedding` 移入 `block_on` 闭包再 pin（此前在闭包外，
    `Handle::try_current` 必失败）

已知边界（注释已注明，不扩面）：`scope_embedding_factory` 在 jni-memory 本就
未安装；`enable_runtime_diagnostics` 钉扎后为 no-op（桥接场景不消费）。

### 9.4 E2E 定稿（crates/ffi/jni/java-test/.../ReActAgentMemoryRailBridgeTest.java）

流程：独立 classloader 现场编译 memory AAR 门面（native 库由门面自己的静态块
触发加载，库缺席时 assumeTrue 跳过）→ builder 配 `embedding(...)`（HTTP 指向
mock `/embeddings`）+ inMemory → `new ReActAgentMemoryRail(memory, scope, config)`
→ registerRail → invoke（payload 带 user_id）→ 断言 wire 请求体含
`<long_term_memory>` 注入标记与 `sys_long_term_memory` 字段 → waitForRails →
waitForMemory → unregisterRail → close。另有"非门面对象构造抛
IllegalArgumentException"测试。

实施期补的两个测试事实（记录供后续维护）：
- **vector_enabled 语义**：无 embedding 的引擎 `vector_enabled=false`，rail
  的 `effective_config()` 会关闭全部记忆开关——注入静默消失（召回守卫
  `user_id.is_empty()` 或 `enabled()` 为假时返回空 fields、prompt 为 None）。
  E2E 因此必须配 embedding（顺带把 `RuntimePinnedEmbedding` 钉扎链路纳入
  跨 .so 覆盖）。
- **注入元数据分层**：`ATTACHMENT_KEY`/`rail_transient` 是 `ctx.inputs` 层
  的 rail 瞬态状态，不出现在 OpenAI wire（请求体只带 role/content）——
  E2E 只断言 wire 标记，metadata 契约（存在性 + 重复注入替换语义）由
  `react_agent_memory_rail.rs` 单元测试断言。
- **坑 2 结论**：原以为 mock 返回非合法抽取 JSON 会让 `waitForMemory` 抛
  `IllegalStateException`——调研证实抽取链路宽容（`MemoryAnalyzer::analyze`
  3 次重试后返回全默认结果而非 Err）。真正的写路径闭环由 mock 识别
  `has_key_information` prompt 特征、返回合法分析 JSON 一次成功；`waitForMemory`
  在 detach **之前**调用（Java 侧 `requireAttached` 拒绝已 detach 的等待）。

### 9.5 验证记录（全部通过）

- `cargo test -p openjiuwen-core runtime_pinned`（4/4：裸线程拒绝创建、
  foreign runtime 路由断言 ×2）
- `cargo test -p openjiuwen-core react_agent_memory_rail`（6/6，含新增注入
  元数据/替换语义单测）
- `cargo test -p openjiuwen-memory-jni`（32/32）
- `cargo clippy`：新代码零新增告警模式（`result_large_err` 等为仓库既有普遍
  模式）
- E2E：`mvn test -Dtest=ReActAgentMemoryRailBridgeTest`（2/2）——双 tokio
  崩溃消失、注入断言通过、异步抽取写闭环、detach/close 借用释放不崩
- 全量 java-test：101/101（含既有 SingleAgentRailBridgeTest 等无回归）

### 9.6 后续与 stash

- BBP demo 适配（换 AAR、assembly=rail 开关、提示词调整、真机回归）仍按
  计划为**独立后续 MR**，不混入本分支。
- `stash@{0}` 存有用户自己的 `DumpDb.java` 与
  `crates/ffi/jni-memory/Android-构建环境与SOP.md`（实施前隔离），恢复时机
  由用户决定：`git stash pop stash@{0}`（或 apply 保留）。后续 BBP demo 适配
  的 Android 构建需要该 SOP 文档。
