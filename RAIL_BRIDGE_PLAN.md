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
