# A2A AgentCard 本地 spec 迁移(Scheme 2)

> 记录 Stage A 4.1/4.4 的实施:把 `openjiuwen_demo` starter 对 `org.a2aproject.sdk.spec.*` 的依赖切到本地 spec 包 `com.openjiuwen.extensions.a2a.spec.*`,使 rust-core / java-core 两种模式统一消费同一份本地 spec。
>
> **本文档重点记录一个非显然的坑**:`A2aAgentCardBuilder` 方法重载的 name clash 会阻塞 lombok annotation processor,引发连锁编译错误,容易被误判为 lombok 配置问题。未来若要进一步统一 `skills` API 必须先理解这个坑。

## 1. 背景:为什么是 Scheme 2

### 1.1 架构关系(用户澄清)

- **agent-core-rust = agent-core-java + agent-core-java-cockpit 的合并替代**(rust-core 模式用)。
- **openjiuwen_extension(agent-core-java-cockpit 制品)**:java-core 模式的扩展层,描述"基于 openjiuwen_src(agent-core-java)的扩展实现 cockpit + A2A 协议能力"。
- **cockpit 未来也不会依赖 agent-core-rust**,cockpit 只在 java-core 模式下工作,**cockpit 不会去掉 a2a-sdk**。
- `openjiuwen-jni` 与 `openjiuwen_extension`(cockpit)是 Stage 1 镜像关系:同包名同类名(162 classes),双模式互斥(rust-core 用 agent-core-rust,java-core 用 cockpit,不能共存)。

### 1.2 三个方案与选择

| 方案 | 思路 | 结论 |
|---|---|---|
| Scheme 1 | starter 加运行时开关(rust-core 用 `com.openjiuwen.*`,java-core 用 `org.a2aproject`) | ❌ Java import 是编译期静态,不能运行时切换;双模式需双源 + `@ConditionalOnClass`,复杂 |
| **Scheme 2** | cockpit + openjiuwen-jni 各加本地 spec 包 `com.openjiuwen.extensions.a2a.spec.*`,starter 单一 import 本地 spec,rust/java core 模式都一样 | ✅ **选定** |
| Scheme 3 | Stage B 时 cockpit 与 openjiuwen-jni 统一去 SDK | ❌ 前提错误:cockpit 永不去 a2a-sdk(java-core 模式永久保留 SDK),故 Stage B 不统一 |

**Scheme 2 的本质**:本地 spec 包同时存在于 cockpit 和 openjiuwen-jni(镜像),starter 只 import 本地 spec,两种 core 模式都解析到同一份本地 spec 包,实现统一。

### 1.3 本地 spec vs SDK spec

| | 本地 spec `com.openjiuwen.extensions.a2a.spec` | SDK spec `org.a2aproject.sdk.spec` |
|---|---|---|
| 来源 | 2.1 新建,对齐 Rust `a2a::AgentCard` wire | a2a-java-sdk-spec jar |
| AgentCard 字段 | 14 字段(record) | 17 字段(多 3 legacy:url/preferredTransport/additionalInterfaces) |
| AgentCapabilities | `Boolean` 装箱(对齐 Rust `Option<bool>` omit-when-None) | primitive `boolean`(总 emit true/false) |
| AgentSkill | 8 字段 record,tags 默认 empty | 8 字段 |
| 序列化 | `@JsonInclude(NON_NULL)` 对齐 Rust `skip_serializing_if` | SDK 默认 |

`A2aSpecConverter`(Jackson `convertValue`,`FAIL_ON_UNKNOWN_PROPERTIES=false`)做 SDK↔local 双向转换,转换时丢弃 3 个 legacy 字段。

## 2. 修改清单

### 2.1 openjiuwen-jni(agent-core-rust,`crates/openjiuwen-jni/java/`)

| 文件 | 改动 |
|---|---|
| `com/openjiuwen/extensions/a2a/spec/*`(10 文件) | 2.1 已创建:AgentCard/AgentCapabilities/AgentSkill/AgentInterface/AgentProvider/AgentExtension/AgentCardSignature/SecurityScheme/SecurityRequirement + A2aSpecConverter |
| `spec/A2aSpecConverter.java`(新) | SDK↔local 转换桥:`toLocalCard(SDK AgentCard)->local AgentCard`、`toSdkCapabilities(local)->SDK AgentCapabilities`(Boolean->boolean,null->false)、`toSdkSkill(local)->SDK AgentSkill`。`MAPPER = new ObjectMapper().configure(FAIL_ON_UNKNOWN_PROPERTIES, false)` |
| `server/A2aAgentCardBuilder.java` | 加 import `A2aSpecConverter`;加 `capabilities(local AgentCapabilities)` overload(内部 `toSdkCapabilities`);加 `skillsLocal(List<local AgentSkill>)` overload(内部循环 `toSdkSkill`)。**sdk 的 `capabilities`/`skills` overload 保留**(cockpit 内部 `A2aSdkAgentCardFactory` 用) |
| `server/OpenJiuwenA2aServer.java` | 加 `getLocalAgentCard()`:`A2aSpecConverter.toLocalCard(agentCard)`,返回本地 `AgentCard` |

### 2.2 openjiuwen_extension(cockpit,`Jiuwen-BBP/openjiuwen_extension/src/main/java/`)

镜像 openjiuwen-jni(Stage 1 mirror,保持同包同类名):

| 文件 | 改动 |
|---|---|
| `com/openjiuwen/extensions/a2a/spec/*`(10 文件) | 从 openjiuwen-jni cp(与 jni 版完全一致) |
| `server/A2aAgentCardBuilder.java` | 同 jni 版:import A2aSpecConverter + `capabilities(local)` + `skillsLocal(local)` overload |
| `server/OpenJiuwenA2aServer.java` | 同 jni 版:加 `getLocalAgentCard()` |

### 2.3 openjiuwen_demo starter(`Jiuwen-BBP/openjiuwen_demo/openjiuwen-a2a-spring-boot-starter/`)

> 用户约束:openjiuwen_demo 修改必须审批。本次 3 处修改已经用户批准。

| 文件 | 改动 |
|---|---|
| `controller/AgentCardController.java` | import `org.a2aproject.sdk.spec.AgentCard` -> `com.openjiuwen.extensions.a2a.spec.AgentCard`;`return openJiuwenA2aServer.getAgentCard()` -> `getLocalAgentCard()` |
| `properties/A2aAgentCardPropertyMapper.java` | import 改本地 spec;`toCapabilities` 返回 `new AgentCapabilities(streaming, pushNotifications, null, stateTransitionHistory)`(record 构造,第 3 参 extensions=null);`toSkill` 返回 `new AgentSkill(...)`,inputModes/outputModes 用 `nullIfEmpty`(null when empty,对齐 wire omit-when-empty);加 `nullIfEmpty` helper |
| `OpenJiuwenA2aAutoConfiguration.java` | line 71 `.skills(...)` -> `.skillsLocal(...)`(因 `skills(List<local>)` 与 `skills(List<sdk>)` 同 erasure 冲突,见 §3) |

### 2.4 5 服务 pom(5.1a,Stage A)

system/carcontrol/ui/navi/finance 5 个服务 pom 移除 `a2a-java-sdk-client` 直接依赖(保留 `a2a-java-sdk-server-common` 留 Stage B 5.1b)。grep 验证 client=0。

## 3. 关键坑:A2aAgentCardBuilder name clash 阻塞 lombok processor

### 3.1 现象

实施 4.1/4.4 时,给 `A2aAgentCardBuilder` 加了 local spec overload:

```java
// 原有(sdk)
public A2aAgentCardBuilder capabilities(AgentCapabilities capabilities) { ... }  // sdk
public A2aAgentCardBuilder skills(List<AgentSkill> skills) { ... }              // sdk

// 新增(local)
public A2aAgentCardBuilder capabilities(com.openjiuwen.extensions.a2a.spec.AgentCapabilities localCapabilities) { ... }
public A2aAgentCardBuilder skills(List<com.openjiuwen.extensions.a2a.spec.AgentSkill> localSkills) { ... }
```

`mvn clean compile` 报一片错误,**但都不是 a2a 相关**:

```
A2aAgentCardBuilder.java:[86,32] name clash: skills(List<spec.AgentSkill>) and skills(List<sdk.AgentSkill>) have the same erasure
AssistantMessage.java:[179,36] cannot find symbol  method builder()  location: class ToolCall
AssistantMessage.java:[213,37] cannot find symbol  method getId()    location: variable call of type ToolCall
SysOperation.java:[48,65] cannot find symbol  method getWorkDir()  location: class LocalWorkConfig
ToolCard.java:[47,24] cannot find symbol  method builder()  location: class ToolInfo
ContextEngineConfig.java:[70,18] cannot find symbol  method isTiktokenCounterEnabled(boolean)
ContextProcessor.java:[313,20] cannot find symbol  method getCode()  location: WriteFileResult
CockpitMcpToolCards.java:[58,13] cannot find symbol  method setTaskSupport(String)  location: CockpitMcpToolCard
```

**误导点**:所有 `@Data`/`@Builder`/`@Setter` 生成的方法(getter/builder/setter)全部 missing,看起来像 **lombok annotation processor 完全没运行**。会让人去查 lombok 配置(pom `annotationProcessorPaths`、lombok 版本与 JDK 21 兼容性等),但配置完全正确:

```xml
<plugin>
    <artifactId>maven-compiler-plugin</artifactId>
    <version>3.11.0</version>
    <configuration>
        <release>21</release>
        <annotationProcessorPaths>
            <path>
                <groupId>org.projectlombok</groupId>
                <artifactId>lombok</artifactId>
                <version>${lombok.version}</version>  <!-- 1.18.32, 支持 JDK 21 -->
            </path>
        </annotationProcessorPaths>
    </configuration>
</plugin>
```

### 3.2 根因

1. **Java 泛型擦除**:`skills(List<spec.AgentSkill>)` 与 `skills(List<sdk.AgentSkill>)` 擦除后 erasure 都是 `List`(更精确说是 `List<AgentSkill>` 的 raw),**Java 不允许同 erasure 的方法重载** -> name clash。
2. **name clash 在 enter 阶段报错**:javac 流程是 parse -> enter symbols -> analyze(annotation processing rounds + semantic check) -> 生成 .class。name clash 在 **enter symbols** 阶段就被检出,这是 **早于 annotation processing** 的阶段。
3. **enter 阶段的 fatal error 阻断了 annotation processing**:lombok processor 还没机会运行,所以 `@Data`/`@Builder` 生成的方法一个都没生成,导致所有引用这些 lombok 生成方法的文件(AssistantMessage/SysOperation/ToolCard/ContextEngineConfig/ContextProcessor/CockpitMcpToolCards...)全部报 "cannot find symbol"。

**关键认知**:lombok 方法大量 missing **不一定是 lombok 配置问题**。如果有一个早于 annotation processing 的 fatal error(如 name clash、parse error),会连带阻断所有 lombok 生成。**第一个 ERROR 是关键线索**(这里是 `A2aAgentCardBuilder.java:[86,32] name clash`),后续 ERROR 可能都是连锁反应。

### 3.3 为什么 capabilities 不冲突

```java
capabilities(AgentCapabilities capabilities)                              // sdk AgentCapabilities
capabilities(com.openjiuwen.extensions.a2a.spec.AgentCapabilities local)  // local AgentCapabilities
```

参数类型是两个**不同的类**(sdk 的 `AgentCapabilities` 与 local 的 `AgentCapabilities` 无继承关系,是独立 record),erasure 不同,**不冲突**,可以共存。

而 `skills` 两个 overload 参数都是 `List<XXX>`,erasure 相同,冲突。

### 3.4 解决

local 的 skills overload **改名** `skillsLocal`,避开同 erasure 冲突;sdk `skills` overload 保留(给 cockpit 内部 `A2aSdkAgentCardFactory` 用):

```java
public A2aAgentCardBuilder skills(List<AgentSkill> skills) { ... }                    // sdk,保留
public A2aAgentCardBuilder skillsLocal(List<com.openjiuwen.extensions.a2a.spec.AgentSkill> localSkills) {
    // 内部 A2aSpecConverter.toSdkSkill 转 sdk,设 this.skills
}
```

改名后 `mvn clean compile` 立即 BUILD SUCCESS,所有 lombok 连锁错误消失。

starter `OpenJiuwenA2aAutoConfiguration` 对应改 `.skills(...)` -> `.skillsLocal(...)`。

### 3.5 未来若要统一 skills API(Stage B 可选)

当前 `skills`(sdk)+ `skillsLocal`(local)双 overload 共存,API 不一致(capabilities 两边同名,skills 一边改名)。若未来想统一(例如 Stage B 删 sdk overload,`skills` 只接受 local),**必须同时改 cockpit 内部 `A2aSdkAgentCardFactory`**:

- `A2aSdkAgentCardFactory.create(List<sdk.AgentSkill> skills, sdk.AgentCapabilities capabilities)` 当前调 `.skills(resolvedSkills)`(sdk)。
- 若 `skills` 改只接受 local,`A2aSdkAgentCardFactory` 需把 `resolvedSkills`(sdk)经 `A2aSpecConverter.toLocalSkill` 转 local 后再调 `.skills(local)`,或参数本身改 local。
- `A2aSpecConverter` 需补 `toLocalSkill(sdk.AgentSkill -> local.AgentSkill)`(当前只有 `toSdkSkill` 反向)。
- cockpit 与 openjiuwen-jni 是镜像,改一处要同步改另一处。

**不建议在 Stage A 动这个**:会扩大 cockpit 内部改动(`A2aSdkAgentCardFactory` + `A2aSpecConverter`),且 cockpit 是 java-core 模式永久保留 SDK 的层,改它用 local 反而绕。Stage B 若整体下沉 server 桥接时一并评估。

### 3.6 关联坑:`invokeStreamingViaNative` double-transform(native streaming,6.3 验证发现)

Stage 4 native streaming 接入时的另一个非显然坑:**Java 与 Rust 各做一次 transformer 转换,方向相反**,导致 Rust 报 `a2a request missing 'query'`。

**现象**:6.3 e2e system->navi,navi-agent tool 触发但失败:`JniA2aClient.nativeSendStreamingStart: send_streaming failed: a2a request missing 'query'` → `A2A native stream failed to start`。LLM 实际传了 `args={"query":"帮我导航到陆家嘴"}`(query 确实在 inputs 里),Rust 却报 missing。

**根因**:`A2ARemoteClient.invokeStreamingViaNative`(agent-core-rust,行 223)原调 Java `A2ATransformer.toA2aRequest(inputs)` 把 flat `{query,conversation_id}` 转成 A2A wire `{message:{role,parts:[{text:query}],context_id}}`,序列化后传给 Rust。但 Rust `build_send_message_request`(transformer.rs:30)期望 **flat** `{query,conversation_id}`(自己构造 `SendMessageRequest`)。两边各转一次:Java 产 wire,Rust 期望 flat,Rust 在顶层找不到 `query`(埋在 `message.parts[0].text`)→ 报 missing。Java `A2ATransformer` 是 SDK 时代遗留(SDK client 需 wire `Message`);native 模式 Rust 自己转,Java 不该再转。

**解决**:`invokeStreamingViaNative` 改传 flat inputs 副本:

```java
Map<String, Object> a2aRequest = enrichA2aRequest(new java.util.LinkedHashMap<>(inputs), inputs);
```

Rust `build_send_message_request` 从 flat 提取 query+conversation_id,extra keys 作为 metadata。`enrichA2aRequest` 基类 no-op(无子类 override),不影响。

**同名不同实现(勿误改)**:`openjiuwen_extension`(cockpit)的 `A2ARemoteClient.java` 是 **SDK 版**(`buildOutboundMessage` 调 `A2ATransformer.toA2aRequest` 后 `A2aClientSpecMapper.toMessage` 转 SDK `Message`,正确),与 openjiuwen-jni **native 版**同名不同实现。**只改 native 版**(cockpit SDK 版保持 `toA2aRequest`)。这与 §1.1 的 jni/extension Stage 1 镜像关系不同:A2ARemoteClient 是按模式分叉(rust native vs java sdk),非同实现镜像。

## 4. 验证

| 验证项 | 命令 | 结果 |
|---|---|---|
| openjiuwen-jni 编译 | `mvn -f crates/openjiuwen-jni/pom.xml clean compile` | BUILD SUCCESS |
| cockpit 编译 | `cd openjiuwen_extension && mvn clean compile -DskipTests` | BUILD SUCCESS |
| starter 编译 | `cd openjiuwen-a2a-spring-boot-starter && mvn clean compile -DskipTests` | BUILD SUCCESS |
| install jar | `./build.sh --clean --install` | EXIT=0(jar -> ~/.m2, .so -> target/debug) |
| 4.6a starter 无 client sdk import | `grep -r 'import org.a2aproject.sdk.client' starter/src` | 0(剩 server/jsonrpc 3+2 留 Stage B 4.6b) |
| 5.1a 5 服务 client dep | `grep -c a2a-java-sdk-client <5 svc>/pom.xml` | 全 0 |
| 6.3 e2e system->navi native streaming | `curl -X POST localhost:8082/api/chat -d '{"message":"帮我导航到陆家嘴"}'` | ✅ message_sent->first_event(status_update)->input_required_release->invoke_complete, eventCount=5, reply="您要去第几个？请回复序号。"(fix double-transform §3.6 后) |
| 6.6 e2e streaming 逐 event + task-id 回填 | system.log `[A2A-TIMING]` + `[RAIL] after tool call` | ✅ eventCount=5 onEvent 逐个;activeTaskId 从 navi event 回填(d51833e9...);⚠️ cancelTask navi server 不支持 tasks/cancel(-32601,Stage B gap),demo 不调(2.10 dead path) |

## 5. 未提交改动

本次修改跨仓(agent-core-rust + Jiuwen-BBP),**未 commit**(用户未要求)。涉及:

- **agent-core-rust**:`A2aSpecConverter.java`(新)、`A2aAgentCardBuilder.java`、`OpenJiuwenA2aServer.java`、spec 包 10 文件(未跟踪)、`A2ARemoteClient.java`(double-transform fix,§3.6)、`DeploymentProperties.java`(card url 0.0.0.0 normalizeExportHost fix,6.3 前置 bug)、tasks.md、本文档
- **Jiuwen-BBP/openjiuwen_extension**:spec 包 10 文件(新)、`A2aAgentCardBuilder.java`、`OpenJiuwenA2aServer.java`
- **Jiuwen-BBP/openjiuwen_demo**:`AgentCardController.java`、`A2aAgentCardPropertyMapper.java`、`OpenJiuwenA2aAutoConfiguration.java`

## 6. 参考

- 权威计划:`/home/liwei/code/docs/jiuwen-bbp-rust-integration-plan.md`
- OpenSpec change:`openspec/changes/a2a-native-rust-drop-sdk/`(design.md D3/D4、tasks.md 4.1/4.4)
- memory:`rust-integration-progress`(Stage 4 阶段 A 进度)
