# 统一适配评估：不同语言序列化转换器适配 rust（2026-08-08）

> 同事提议：不同语言的 JSON 序列化转换器适配 rust 的就行，搞成统一的适配——未来 arkts/python 等语言都这样，rust 侧就不用改。
> 本文基于规则 1-5（见 `data-structure-rules-and-compliance.md`）、41 个数据结构适配机制（类 1/2/3）和代码现状评估。

## 一、结论

- **好搞**：rust 契约已定（wire 键 = rust 字段名 snake），Java 已有 SNAKE_CASE 策略先例；未来语言照抄"POJO + SNAKE_CASE 策略"模式即可覆盖大部分类型。
- **难搞**：类 2 的行为特例适配（值替换/归一化/校验）——"一处配置"覆盖不到，只能"统一机制 + 手写点收敛"。
- **目标校准**："每个语言只写一个序列化器配置"**达不到**；"rust 不改 + 每语言适配成本最小化"**已基本达成**。已落地：类 1 统一为 1 处（原类 3 的 6 个 + 原类 2 的 ReActAgentConfig 按机制并入，共 15 个；类 3 清零）；剩余：类 2 的 2 个行为特例类型、上行 schema 化。

## 二、为什么"每个语言只写一个序列化器配置"达不到

序列化器配置（SNAKE_CASE 策略）只能做**键名转换**（POJO 字段名 ↔ snake 键），要求两端都有可映射的 POJO 且字段直射。三种情况覆盖不了：

### 情况 A：行为特例型（类 2 剩余 2 个）——序列化行为不是字段直射

```java
// McpAsyncTaskProgressPayload.toNotifyMap() 的值替换：
map.put("message", message != null ? message : "");   // null → "" 值替换
if (mcpTaskId != null) { map.put("mcp_task_id", mcpTaskId); }  // 条件 put
```

SNAKE_CASE 策略只做键名转换，做不了**值替换/条件 put/归一化/校验**这些序列化行为——只能手写（或 @JsonCreator + @JsonInclude 组合近似，等价风险高）。ReActAgentConfig 曾是 compute 型（合成 client_id）——POJO getter 懒加载后无需手写，已并入类 1；剩余 2 个是纯行为特例，保持手写。

## 三、41 个数据结构的适配机制分布（类 1/2）

### 类 1：Java 命名策略（1 处配置，15 个）✅ 已统一

POJO 按 Java 规范写（camelCase），序列化器配命名策略（SNAKE_CASE），wire 自动转 snake；上行动态结构加 `@JsonTypeInfo` 多态注解，final+builder 的 POJO 加 `@JsonCreator`。**未来语言照抄模式，适配成本最低。**

**已统一为 1 处**：此前是 4 个实例（2 Jackson SNAKE_CASE + 2 Gson LOWER_CASE_WITH_UNDERSCORES），分散在 3 个模块、跨 2 个序列化库；现收敛为全局唯一的 `BridgeMappers.SNAKE`（`com.openjiuwen.core.common.schema`，线程安全可共享）：

| 适配器 | 库 | 类型 | 方向 |
|---|---|---|---|
| `BridgeMappers.SNAKE`（全局唯一）| Jackson SNAKE_CASE | DuplexControllerConfig、ReactRuntimeConfig、ContextEngineConfig | 下行（Java→rust）|
| `BridgeMappers.SNAKE` | Jackson SNAKE_CASE | McpServerConfig、McpToolCard | 双向 |
| `BridgeMappers.SNAKE` | Jackson SNAKE_CASE | ModelCallInputs、ToolCallInputs、ToolCallInputsWithMeta | 上行（rust→Java，rail）|
| `BridgeMappers.SNAKE` + `@JsonTypeInfo` | Jackson SNAKE_CASE | ControllerOutputChunk、ControllerOutputPayload、DataFrame、OutputSchema | 上行（rust→Java，流解析，原类 3 并入）|
| `BridgeMappers.SNAKE` + `@JsonCreator` | Jackson SNAKE_CASE | AgentStreamEvent、AgentStreamEventType | 上行（rust→Java，事件帧，原类 3 并入；枚举按 name，final+builder 用 @JsonCreator）|
| `BridgeMappers.SNAKE` | Jackson SNAKE_CASE | ReActAgentConfig | 下行（Java→rust，单代理配置，原类 2 并入；POJO getter 懒加载合成 client_id，compute 无需下沉 rust）|

- DuplexReActAgent 的 `SNAKE_MAPPER`、JniMcpClient 的 `MAPPER` → 改用 `BridgeMappers.SNAKE`（删除本地实例）
- JniReActAgent / JniDuplexReActAgent 的 Gson（rail 反序列化）→ `BridgeMappers.SNAKE.readValue`（删除 2 个 Gson 实例）
- ControllerStreamHydrator / OutputSchema.fromMap 的手写 parse → `BridgeMappers.SNAKE.convertValue`（@JsonTypeInfo 多态分派 + @JsonCreator；原类 3 的 6 个类型按机制并入本类，legacy 双形状分支删除）
- ReActAgentConfig 的 toConfigMap → `BridgeMappers.SNAKE.writeValueAsString`（删手写 map ~65 行；POJO 序列化与 toConfigMap 逐键等价，已验证）
- 验证：SNAKE 序列化 DuplexControllerConfig 输出 `rail_role`（snake）、readValue 反序列化 ToolCallInputs / DataFrame 多态（snake 键 → camelCase 字段）正确、手写 parse vs Jackson 等价（双测试程序）
- 其他文件的 Gson（ResourceMgr/ReActAgent 等）是 Map/手写 map 解析，命名策略无关，保留

**调用点（6 个文件）**：

| 文件 | 处数 | 用法 | 覆盖类型 |
|---|---|---|---|
| DuplexReActAgent | 7 | `convertValue`×5 + `writeValueAsString`×2（buildRustAgent 组装配置 + configure 同步）| DuplexControllerConfig、ReactRuntimeConfig、ContextEngineConfig |
| JniMcpClient | 7 | `writeValueAsString`×3（创建/args/params）+ `readValue`×4（工具列表/错误/结果/响应）| McpServerConfig、McpToolCard |
| JniReActAgent / JniDuplexReActAgent | 3 | `readValue`×3（ToolCallInputs×2 + roundContextJson Object 解析）| ModelCallInputs、ToolCallInputs、ToolCallInputsWithMeta |
| ControllerStreamHydrator | 3 | `convertValue`×3（Chunk + DataFrame 帧 + AgentStreamEvent，@JsonTypeInfo 多态）| ControllerOutputChunk、ControllerOutputPayload、DataFrame、AgentStreamEvent |
| ReActAgent | 1 | `writeValueAsString`×1（configure 单代理配置，原 toConfigMap 替换）| ReActAgentConfig |
| OutputSchema | 1 | `convertValue`×1（fromMap）| OutputSchema |

### 类 2：Java 手写 Map（行为特例，2 个）

序列化行为特例（值替换/条件 put/归一化/校验）命名策略替代不了，只能手写 toMap/toNotifyMap。**保持手写合理（注解化等价风险高）。**

**为什么存在**：类 1 的命名策略只做**键名转换**（POJO 字段名 ↔ snake 键），要求"值 = 字段直射"。类 2 的序列化**行为**（值替换/条件 put/归一化/校验）不是字段直射能表达的——策略做不了行为，只能手写 put。这是"键名归策略，行为归手写"的分工。

| 类型 | 适配器 | 行为特例 |
|---|---|---|
| BackgroundDelegationCompletionPayload | `toMap()`/`fromMap()` | final+builder、a2aTaskId blank 跳过、stringOrNull/booleanValue 归一化、必填校验 |
| McpAsyncTaskProgressPayload | `toNotifyMap()`/`fromProgressMap()` | final+builder、条件 put、message null→"" 值替换、归一化、stage 校验、`requestedSchema` 协议键 |

> ReActAgentConfig 已并入类 1（纯 compute，POJO getter 懒加载 + SNAKE 序列化，逐键等价验证通过）。剩余 2 个是"序列化行为特例"（值替换/归一化/校验），注解化等价风险高，保持手写。


### 不过桥（24 个）

Task、EventType、StreamMode、MatchContext、MatchResult、Result、TagMatchStrategy、RunnerConfig、SyntheticTaContent、BaseMessage、AssistantMessage、SystemMessage、ToolMessage、UserMessage、ToolCall、ModelRequestConfig、ControllerOutput、ToolCard、ToolInfo、AgentCard、DuplexGatedToolKeys、McpTaskStatusMessages、McpTaskToolCard、PendingRemoteView

> 注：其中 ModelRequestConfig/ModelClientConfig 嵌在类 1 的 ReActAgentConfig 序列化里过桥（不独立过桥）；ToolCall 嵌在消息里过桥；ControllerOutput 经 converter 转 OutputSchema 列表过桥（本身不过桥）。这些类型无需语言侧适配器。

### 汇总

| 类 | 数量 | 未来语言适配成本 |
|---|---|---|
| 类 1（命名策略）| 15 | 低（照抄 SNAKE_CASE 配置 + @JsonTypeInfo + @JsonCreator；Java 侧已统一为 1 处 `BridgeMappers.SNAKE`）|
| 类 2（手写 Map）| 2 | 中（行为特例，保持手写合理）|
| 不过桥 | 24 | 无 |

## 四、为什么"rust 不改 + 适配成本最小化"已基本达成

1. **rust 契约已钉死**：wire 键 = rust 字段名（snake），rust 侧零迁就 Java 的 rename（只剩 type 关键字、requestedSchema 两个豁免，都是契约本身）。未来 arkts/python 消费的契约就是现在这个，不会变。
2. **Java 侧适配机制已收敛成 2 类**（见第三节），每类内部是统一模式：
   - 类 1：命名策略（已统一为 1 处：`BridgeMappers.SNAKE`）
   - 类 2：手写 Map（模板：toMap / toNotifyMap）
3. **规则文档齐全**（`data-structure-rules-and-compliance.md`）：每个类型的类别、豁免、为什么豁免都写清。未来语言照着落地，不用考古。


