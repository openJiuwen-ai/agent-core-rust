# 构建 ReActAgent

Java 版本的 `ReActAgent` 是 Rust 后端的 JNI 薄封装，负责把 Java 的 AgentCard、配置、工具和输入转换为 Rust 可消费的 JSON。模型推理、ReAct 循环和工具调用在 Rust 中执行。

本文以“天气查询助手”为例，按“提示词 → 工具 → Agent → 运行结果”的顺序完成一个 Java/JNI ReAct 应用。Java 侧负责组装对象，Rust 侧负责实际的推理循环。

![Java ReActAgent JNI 执行流程](../../../images/react-agent-java.svg)

图中左侧是 Java 应用入口，中间 JNI 负责边界转换，右侧 Rust Core 负责 ReAct 循环；工具调用可以回调 Java 工具，结果再经 JNI 返回并写回上下文。

## 应用设计流程

一次请求遵循“思考（Thought）→ 行动（Action）→ 观察（Observation）”循环：模型先判断是否需要调用工具；需要时由 Rust 通过 JNI 回调 Java 工具，工具结果写回上下文后进入下一轮；不需要工具时直接生成最终答案。

## 创建 AgentCard

```java
import com.openjiuwen.core.singleagent.ReActAgent;
import com.openjiuwen.core.singleagent.schema.AgentCard;

AgentCard card = AgentCard.builder()
        .id("weather-react-agent")
        .name("Weather ReAct Agent")
        .description("通过工具查询天气并生成回答")
        .inputParams(java.util.Map.of(
                "type", "object",
                "properties", java.util.Map.of(
                        "query", java.util.Map.of("type", "string")
                ),
                "required", java.util.List.of("query")
        ))
        .build();

ReActAgent agent = new ReActAgent(card);
```

## 配置模型

### 创建系统提示词

系统消息应明确 Agent 的角色、工具使用条件和回答约束：

```java
String systemPrompt = "你是一个天气助手。需要实时天气时调用 get_weather，" +
        "工具返回结果后用简洁中文回答。";
```

动态日期或用户变量可以先按[Java 版本提示词模板](../../基础功能/Java版本/填充提示词模板.md)完成字符串填充，再放入 `promptTemplate` 消息列表。

可以用链式配置方法设置 provider、模型、提示词和循环次数：

```java
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;

ReActAgentConfig config = new ReActAgentConfig()
        .configureModelClient(
                "OpenAI",
                System.getenv("API_KEY"),
                "https://api.openai.com/v1",
                "gpt-4o-mini",
                true)
        .configureMaxIterations(6)
        .configurePromptTemplate(java.util.List.of(
                java.util.Map.of(
                        "role", "system",
                        "content", "你是一个天气助手，需要时调用天气工具。"
                )
        ));

agent.configure(config);
```

也可以通过 `ReActAgentConfig.builder()` 设置 `modelClientConfig`、`modelConfigObj`、`promptTemplate`、`customHeaders` 和 `maxIterations`。当前 Java API 的提示词模板是消息 Map 列表；动态字符串填充方式见[填充提示词模板](../../基础功能/Java版本/填充提示词模板.md)。

## 注册工具

Java 工具通过 `registerTool` 注册。该方法同时更新 Java 能力管理器、Runner 资源管理器和 Rust JNI Agent：

```java
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;

ToolCard weatherCard = ToolCard.builder()
        .id("weather")
        .name("get_weather")
        .description("查询城市天气")
        .inputParams(java.util.Map.of(
                "type", "object",
                "properties", java.util.Map.of(
                        "city", java.util.Map.of("type", "string")
                ),
                "required", java.util.List.of("city")
        ))
        .build();

LocalFunction weather = new LocalFunction(weatherCard, inputs ->
        java.util.Map.of(
                "city", inputs.get("city"),
                "condition", "晴",
                "temperature", "22℃"
        ));

agent.registerTool(weather);
```

也可以注册 `McpTool` 或其他 `Tool` 子类。只构造 `ToolCard` 不会提供执行逻辑；工具卡和 Java 实例都必须注册。工具 API 详见[Java 版本自定义工具](../../基础功能/Java版本/自定义工具.md)。

## 非流式运行

`invoke` 接收一个包含 `query` 的 Map；`conversation_id` 可用于让 Rust 后端复用会话上下文。Java core 的 `Session` 参数在当前 JNI Agent 路径中可以传 `null`：

```java
import java.util.Map;

Object result = agent.invoke(Map.of(
        "query", "北京今天的天气怎么样？",
        "conversation_id", "weather-demo-001"
), null);

System.out.println(result);
```

返回值通常是包含 `output` 和 `result_type` 的 `Map`。如果输入不是 Map 或缺少可用查询，Agent 会抛出参数错误。

例如用户输入“查询北京今天的天气”，工具返回结果后，`output` 可以是：

```text
北京今天晴，气温 22℃。适合外出，建议根据体感温度适当增减衣物。
```

## 流式运行

`stream` 返回 `Iterator<Object>`。每一项通常是 `{type, payload}` 结构的 Map，由 Rust 输出帧转换而来：

```java
import com.openjiuwen.core.session.stream.StreamMode;
import java.util.Iterator;
import java.util.List;
import java.util.Map;

Iterator<Object> stream = agent.stream(
        Map.of("query", "查询上海天气"),
        null,
        List.of(StreamMode.OUTPUT)
);

while (stream.hasNext()) {
    System.out.println(stream.next());
}
```

`streamModes` 参数为 Java API 兼容参数，Rust 当前负责实际分块。使用完毕后调用 `agent.destroy()` 释放 JNI 原生句柄。

## 回调与生命周期

可通过 `registerCallback` 注册 Java 回调，监听 `AgentCallbackEvent` 生命周期事件；回调会经 JNI 传回 Rust ReAct 循环。生产环境应在应用关闭或 Agent 不再使用时调用 `destroy()`，并避免在已销毁对象上再次调用 `invoke` 或 `stream`。

## 完整示例

下面把模型配置、工具注册和一次调用串起来：

```java
import com.openjiuwen.core.foundation.tool.ToolCard;
import com.openjiuwen.core.foundation.tool.function.LocalFunction;
import com.openjiuwen.core.singleagent.ReActAgent;
import com.openjiuwen.core.singleagent.agents.ReActAgentConfig;
import com.openjiuwen.core.singleagent.schema.AgentCard;

import java.util.List;
import java.util.Map;

AgentCard card = AgentCard.builder()
        .id("weather-react-agent")
        .name("Weather ReAct Agent")
        .description("通过工具查询天气并生成回答")
        .build();

ReActAgentConfig config = new ReActAgentConfig()
        .configureModelClient(
                "OpenAI",
                System.getenv("API_KEY"),
                System.getenv().getOrDefault("API_BASE", "https://api.openai.com/v1"),
                System.getenv().getOrDefault("MODEL_NAME", "gpt-4o-mini"),
                true)
        .configureMaxIterations(6)
        .configurePromptTemplate(List.of(Map.of(
                "role", "system",
                "content", "你是天气助手，需要时调用 get_weather。"
        )));

ReActAgent agent = new ReActAgent(card);
agent.configure(config);

ToolCard toolCard = ToolCard.builder()
        .id("weather")
        .name("get_weather")
        .description("查询城市天气")
        .inputParams(Map.of(
                "type", "object",
                "properties", Map.of("city", Map.of("type", "string")),
                "required", List.of("city")
        ))
        .build();
LocalFunction weather = new LocalFunction(toolCard, inputs -> Map.of(
        "city", inputs.get("city"),
        "condition", "晴",
        "temperature", "22℃"
));
agent.registerTool(weather);

Object result = agent.invoke(Map.of(
        "query", "查询北京今天的天气",
        "conversation_id", "weather-001"
), null);
System.out.println(result);
agent.destroy();
```

如果使用 MCP 或 RESTful 服务，将示例中的 `LocalFunction` 替换为对应 `Tool` 实例，并保留 `agent.registerTool(tool)` 这一步即可。
