# 构建 DuplexAgent

Java 版本的双工智能体由 `DuplexReActAgent`、`ReactRuntimeConfig` 和 `DuplexControllerConfig` 组成。Java 层负责配置、回调和类型适配，双工 Controller、Matcher、ReAct 循环和原生流由 Rust JNI 后端执行。

![Java DuplexAgent JNI 执行流程](../../../images/duplex-agent-java.svg)

图中将 Java 会话入口与 Rust 双工控制器分层展示；Matcher 决定前台、后台或远程执行路径，所有输出、事件和进度再通过 Java Stream 返回。

## 应用设计流程

Java DuplexAgent 的组装顺序是：

1. 创建 `ReActAgentConfig`，再用 `ReactRuntimeConfig` 加入系统提示词和流式策略。
2. 构造 `DuplexReActAgent`，初始化 JNI 原生句柄和双工 Controller。
3. 用 `DuplexControllerConfig` 开启并行查询、UA 原子提交或 Host/Worker Rail。
4. 注册工具、Matcher 或 Rail，最后为每个会话创建 `AgentSessionApi`。
5. 调用 `invoke` 或 `stream`，持续消费输出、事件和后台任务进度。

如果场景不需要持续会话或并行委派，使用 Java `ReActAgent` 可以减少 Controller 和 Session 配置。

## 创建运行配置

先复用 ReAct 配置，再指定系统提示词：

```java
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.duplexagent.react.ReactRuntimeConfig;

ReActAgentConfig reactConfig = new ReActAgentConfig()
        .configureModelClient(
                "OpenAI",
                System.getenv("API_KEY"),
                "https://api.openai.com/v1",
                "gpt-4o-mini",
                true)
        .configureMaxIterations(8);

ReactRuntimeConfig runtimeConfig = new ReactRuntimeConfig(
        reactConfig,
        "你是一个可以处理多个并行任务的助手，需要时调用工具或委派任务。"
);
```

也可以用 `ReactRuntimeConfig.builder()` 设置 `reactConfig`、`systemPrompt`、`agentId`、`historyMessages`、`contextProcessors`、`backgroundCompletionPolicy` 和 `llmStreaming`。

## 创建 DuplexReActAgent

```java
import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import com.openjiuwen.core.singleagent.schema.AgentCard;

AgentCard card = AgentCard.builder()
        .id("duplex-demo")
        .name("Duplex Demo Agent")
        .description("支持并行任务和持续会话")
        .build();

DuplexReActAgent agent = new DuplexReActAgent(card, runtimeConfig, null);
```

第三个参数是可选的 `ContextEngineConfig`。构造时会创建 JNI 原生句柄和 Java 侧 Controller/Matcher 外壳；必须在构造成功后再配置工具或调用会话接口。

## 配置 DuplexController

`DuplexControllerConfig` 继承 `ControllerConfig`，并提供双工开关：

```java
import com.openjiuwen.core.duplexagent.base.DuplexControllerConfig;

DuplexControllerConfig config = new DuplexControllerConfig();
config.setEnableParallelCoordination(true);
config.setAllowParallelSessionQueries(true);
config.setEnableSessionUaAtomicity(true);
config.setEnableInFlightDelegationPlaceholder(true);
config.setEnableBackgroundCompletionEvent(true);
config.setRailRole(DuplexControllerConfig.RailRole.HOST);
config.setWorkerBgHistoryMode(DuplexControllerConfig.WorkerBgHistoryMode.ISOLATED);

agent.configure(config);
```

常用配置包括：

| Java 字段 | 作用 |
| --- | --- |
| `enableParallelCoordination` | 启用 Matcher 并行协调 |
| `enableImmediateMatcherToolDispatch` | 命中 Matcher 后立即分派工具 |
| `allowParallelSessionQueries` | 同一会话允许并行查询 |
| `enableSessionUaAtomicity` | User/Assistant 按轮次原子提交 |
| `enableInFlightDelegationPlaceholder` | 为在途委派写入合成占位消息 |
| `enableBackgroundCompletionEvent` | 后台委派完成后发送新输入事件 |
| `railRole` | `NONE`、`HOST` 或 `WORKER` |
| `workerBgHistoryMode` | Worker 的后台历史可见范围 |

`configure` 会把可序列化配置同步到 Rust；对于 Host/Worker 委派，还必须注册对应的远程 Agent、MCP 或工具能力。

## 注册工具和 Rail

双工 Agent 可以通过能力管理器注册工具卡，也可以注册 Rail：

```java
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.singleagent.rail.AgentRail;

ToolCard searchCard = ToolCard.builder()
        .id("search")
        .name("search")
        .description("搜索知识库")
        .build();
agent.getAbilityManager().add(searchCard);

agent.registerRail(new AgentRail() { });
```

可执行 Java 工具仍应按 [Java 版本自定义工具](../../基础功能/Java版本/自定义工具.md) 的方式创建，并确保工具实例能够被 Rust JNI 侧解析。`registerRail`、`addMatcher` 和 `addTaskExecutor` 的扩展点适合需要自定义任务路由的应用。

## 非流式调用

双工调用必须提供 `AgentSessionApi`。没有 Session 时，Java API 会抛出 `AGENT_CONTROLLER_RUNTIME_ERROR`：

```java
import com.openjiuwen.core.session.AgentSessionApi;
import java.util.Map;

AgentSessionApi session = new AgentSessionApi("duplex-conversation-001");
Object output = agent.invoke(
        Map.of("query", "安排一个北京周末行程"),
        session
);
System.out.println(output);
```

## 流式调用

`stream` 返回 `Iterator<Object>`。常用输出模式为 `StreamMode.OUTPUT`：

```java
import com.openjiuwen.core.session.stream.StreamMode;
import java.util.List;
import java.util.Map;

var stream = agent.stream(
        Map.of("query", "查询三个城市的天气并比较"),
        session,
        List.of(StreamMode.OUTPUT)
);

while (stream.hasNext()) {
    System.out.println(stream.next());
}
```

远程 A2A 场景建议只转发 `OUTPUT`，避免把内部 Agent 事件暴露给远程协议。具体事件 Map 的 `type` 和 `payload` 结构以当前 JNI artifact 为准。

## Host/Worker 与资源释放

Host 通常将 `railRole` 设为 `HOST` 并开启并行协调；Worker 通常设为 `WORKER`，并根据需要使用 `ISOLATED` 历史模式和 User/Assistant 原子提交。两端都必须配置可解析的委派工具或远程能力。

会话结束后调用 `agent.releaseSession(session.getSessionId())`；应用关闭时还应停止 Controller、MCP/A2A 客户端并释放 JNI 句柄。当前 Java Duplex 类没有公开统一的 `destroy()`，不要在后台任务仍运行时直接丢弃 Agent 引用。
