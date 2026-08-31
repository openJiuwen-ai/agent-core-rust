# A2aAgentCard 下沉 rust core + 薄壳清扫（JNI 只留数据传递）

## 决策（已由用户确认）

1. **簿壳清扫**：`A2AAgentCardAdapter.java`（JNI 仓）删死方法（`fromA2aAgentCard`/`toA2aCard`/`fromA2aCard`）+ 硬编码默认值 —— 随下沉一次性删除整个容器类。
2. **完整下沉**：A2A 卡转换逻辑全进 rust core，JNI 只流跨语言数据。薄壳 `A2AAgentCardAdapter.java` 删除，薄壳 `A2ARemoteClient` 只把 openjiuwen `AgentCard` 序列化跨 JNI；rust 用现成 `openjiuwen_agent_card_to_a2a` 做唯一转换点。
3. **openjiuwen 形态输入**：传给 rust 的 card 是原生 openjiuwen `AgentCard`（含 `inputParams`/`outputParams`），rust 做完整 toA2aAgentCard 拼接（supported_interfaces 按 endpoint 重建）。
4. **BBP 不改**：`openjiuwen_extension` 依赖 a2a-java-sdk 是 gold 内核正当底层依赖；demo 的 sdk 类型是薄壳公共 API 签名带进来的传递依赖，不构成「demo 绕 extension 直调 sdk」。**不改 demo/BBP**。

## 现状（已核实）

- 薄壳引用面：`A2AAgentCardAdapter` 只在薄壳 `A2ARemoteClient`（`A2ARemoteClient.java:12/82/98/507/516`）被消费；server 侧 `A2aAgentCardBuilder`/`A2aSpecConverter` 是发布卡，独立不受影响。
- 薄壳构造链路：`A2ARemoteClient(config, card)` → `convertToA2aCard(card, endpoint)` → `A2aAgentCard.toMap()` → `this.card`（A2A 形态 map）。
- `this.card` 消费点：
  - `a2aCardMap()` → 薄壳 `StreamingRemoteAgent` `transportConfig["card"]` → nativeCreate → JNI `TransportConfigTemplate.card` → rust `LfA2aClient.config.card` → `openjiuwen_agent_card_to_a2a`。
  - `resolveEffectiveCard()` → `invokeStreamingViaNative` 里 `resolveServiceBaseUrl`/`resolveAgentName`（URL/name 解析，`resolveServiceBaseUrl`/`normalizeJsonRpcUrl` 已 JNI 转发 rust）。
- 既有 native 模式：`JniA2aClient.nativeFromAgentCard(String cardJson) -> String`，注册在 `jni_a2a.rs`（1006-1018 附近），russ core `transformer::from_agent_card` 承接。
- **字段形态 gap**：openjiuwen `AgentCard`（Lombok `@Data`，BaseCard=id/name/description，AgentCard+inputParams/outputParams）Jackson 序列化是 **camelCase**（`inputParams`/`outputParams`）；rust `openjiuwen_agent_card_to_a2a` 现读 **snake** `input_params`/`output_params`。需 rust 兼容 camel。
- rust core 已有 `openjiuwen_agent_card_to_a2a(card: &Value, endpoint: &str) -> Option<a2a::AgentCard>`（`a2a_agent_card_adapter.rs`），已做 description 拼接 + `[input_params]`/`[output_params]` + 默认 SupportedInterface + modes 常量，与 Java gold `toA2aAgentCard` 对齐；A2A 形态输入时描述保留幂等（新增测试已验证）。A2A 卡容器以 rust `a2a::AgentCard` 承担（SDK 类型），不另造新容器。

## 步骤（小块推进）

### Step 1 — rust core：`openjiuwen_agent_card_to_a2a` 兼容 camel 字段
文件：`crates/openjiuwen-core/src/extension/a2a/common/a2a_agent_card_adapter.rs`
- `build_description` 读取时兼容 `inputParams`（camel）与 `input_params`（snake）：写一个 `field_camel_or_snake(value, "inputParams", "input_params")` helper。
- 补测试：camel 形态 openjiuwen 卡（`{"name","description","inputParams","outputParams"}`）→ description 拼接正确、supported_interfaces 重建、url/modes 断言。
- `cargo build -p openjiuwen-core` + 单测。

### Step 2 — JNI rust：新增 `nativeToA2aAgentCardMap` native
文件：`crates/openjiuwen-jni/src/jni_a2a.rs`
- 新增 `a2a_native_to_a2a_agent_card_map`（`extern "system"`）：入参 `cardJson`、`endpoint`，解析后调 `crate::extension::a2a::transformer::openjiuwen_agent_card_to_a2a`，`Some` → `serde_json::to_string` 返回 A2A 卡 JSON；`None` → 错误 envelope。
- 注册进 native 方法表（`nativeToA2aAgentCardMap`，参照 `nativeFromAgentCard` 注册写法）。
- `cargo build -p openjiuwen-jni`。

### Step 3 — 薄壳 JniA2aClient：新增 `toA2aAgentCardMap` 包装
文件：`crates/openjiuwen-jni/java/com/openjiuwen/jni/JniA2aClient.java`
- 新增 `private static native String nativeToA2aAgentCardMap(String cardJson, String endpoint);`
- 新增 `public static Map<String, Object> toA2aAgentCardMap(String cardJson, String endpoint)` 包装（参照 `fromAgentCard` 的错误处理：native 异常 → log + null；parse → map）。

### Step 4 — 薄壳 A2ARemoteClient：构造改用 native
文件：`crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/client/A2ARemoteClient.java`
- 新增私有 helper `private static Map<String, Object> convertToA2aCardMap(AgentCard card, String endpoint)`：把 openjiuwen `AgentCard` 用既有 `MAPPER` 序列化成 JSON，调 `JniA2aClient.toA2aAgentCardMap(json, jsonRpcUrl)`，parse 返回 map。
- 构造（两处 `:82` `:98`）：`this.card = convertToA2aCardMap(card, endpoint)`（不再走 `A2aAgentCard.toMap()`）。
- 删 `convertToA2aCard`（:507-517）与 `import com.openjiuwen.extensions.a2a.common.A2AAgentCardAdapter`（:12）。
- `resolveEffectiveCard`/`invokeStreamingViaNative`/`a2aCardMap()` 保持不变（`this.card` 仍是 A2A 形态 map，仅来源变为 native）。

### Step 5 — 删除薄壳 A2AAgentCardAdapter
文件：`crates/openjiuwen-jni/java/com/openjiuwen/extensions/a2a/common/A2AAgentCardAdapter.java`
- 整文件删除（Step 4 后已无引用；Step 6 若 a2aCardMap 无消费者则一并处理引用）。

### Step 6 — 薄壳 StreamingRemoteAgent：transportConfig["card"] 改 openjiuwen 形态
文件：`crates/openjiuwen-jni/java/com/openjiuwen/core/runner/drunner/remoteclient/StreamingRemoteAgent.java`
- `transportConfig.put("card", ...)` 从 `a2a.a2aCardMap()`（A2A 形态）改为：序列化构造时持有的 openjiuwen `AgentCard`（`card instanceof AgentCard ? card : builder`），即把 `AgentCard` 对象 `MAPPER.writeValueAsString` 后放入 —— 满足「openjiuwen 形态输入」。
- 检查 `A2ARemoteClient.a2aCardMap()` 是否还有其他消费者；若无则删该方法（属于薄壳逻辑收口）。若 `a2aCardMap` 仍被引用，保留但文档注明「失效依赖，随薄壳删」。
- 确认 nativeCreate 后 rust `LfA2aClient` 收到的是 openjiuwen JSON → `openjiuwen_agent_card_to_a2a` 直接消费（Step 1 已兼容 camel）。

### Step 7 — 验证
- `cargo build -p openjiuwen-core`、`cargo build -p openjiuwen-jni`、`cargo clippy -p openjiuwen-core`。
- `cargo test -p openjiuwen-core -- --test-threads=1`（Step 1 新增 camel 测试跑绿；core 既有 2685 全过）。
- **java 侧验证边界**：openjiuwen-jni 的 java 源码编译由 demo maven 承担，本仓无 java 编译 gate；用 `grep` 确认薄壳内无残留 `A2AAgentCardAdapter` 引用 + 语法自查（改动小且机械）。

## 验证边界 / 风险

- BBP/demo 不改（决策 4）。
- `LfA2aClient` 收到 openjiuwen JSON 后走 `openjiuwen_agent_card_to_a2a` —— 该函数转为唯一转换点，A2A 形态兼容测试保留作回归。
- 薄壳 `A2ARemoteClient.this.card` 语义不变（仍 A2A 形态 map 供 effectiveCard 解析），只是来源变 native —— 行为等价的低风险改动。
- 不动 server 侧 `A2aAgentCardBuilder`/`A2aSpecConverter`/`OpenJiuwenA2aServer`（发布卡独立面）。