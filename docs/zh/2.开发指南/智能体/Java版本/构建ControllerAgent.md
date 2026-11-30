# 构建 ControllerAgent

Java `ControllerAgent` 是 Controller 的 Agent 外壳。Controller 负责事件队列、任务管理、调度和任务执行器；它本身不负责 ReAct Prompt 或模型调用，模型能力通常由注册的 `TaskExecutor` 提供。

![Java ControllerAgent JNI 执行流程](../../../images/controller-agent-java.svg)

Java 侧的 `InputEvent` 和 `EventHandler` 经过 JNI 进入 Rust Controller Runtime；任务执行完成后，结构化结果通过 `AgentSessionApi` 的结果流返回 Java。

## 应用设计流程

ControllerAgent 的典型组装顺序是：

1. 创建 `AgentCard`、`ControllerConfig` 和 `Controller`。
2. 构造 `ControllerAgent`，让 Controller 初始化任务管理器、事件队列和调度器。
3. 注册 `EventHandler`，把 `InputEvent` 转成业务任务。
4. 按 `taskType` 注册 `TaskExecutor`，在执行器中调用模型或工具。
5. 使用 `invoke` 获取批量结果，或使用 `Controller.stream` 读取增量帧。

Controller 负责“任务怎么流转”，TaskExecutor 负责“任务具体做什么”。

## 创建 ControllerAgent

```java
import com.openjiuwen.core.controller.Controller;
import com.openjiuwen.core.controller.ControllerConfig;
import com.openjiuwen.core.singleagent.ControllerAgent;
import com.openjiuwen.core.singleagent.schema.AgentCard;

AgentCard card = AgentCard.builder()
        .id("controller-agent")
        .name("Controller Agent")
        .description("由 Controller 调度任务")
        .build();

ControllerConfig config = new ControllerConfig();
config.setMaxConcurrentTasks(4);
config.setEnableTaskPersistence(true);

Controller controller = new Controller();
ControllerAgent agent = new ControllerAgent(card, controller, config);
```

构造函数会初始化 Controller 的 TaskManager、TaskScheduler、EventQueue 和 ContextEngine。可通过 `agent.getController()` 访问 Controller。

## 配置事件处理器

`EventHandler` 是抽象类，必须实现四个事件方法。返回值是可选的结果 Map：

```java
import com.openjiuwen.core.controller.modules.EventHandler;
import com.openjiuwen.core.controller.modules.EventHandlerInput;
import java.util.Map;

EventHandler handler = new EventHandler() {
    @Override
    public Map<String, Object> handleInput(EventHandlerInput input) {
        System.out.println("收到输入：" + input.getEvent());
        return null;
    }

    @Override
    public Map<String, Object> handleTaskInteraction(EventHandlerInput input) {
        return null;
    }

    @Override
    public Map<String, Object> handleTaskCompletion(EventHandlerInput input) {
        return null;
    }

    @Override
    public Map<String, Object> handleTaskFailed(EventHandlerInput input) {
        return null;
    }
};

agent.getController().setEventHandler(handler);
```

应用需要在 `handleInput` 中根据业务事件创建或路由任务；如果没有合适的事件处理器，输入不会自动变成可执行任务。

## 注册 TaskExecutor

`TaskExecutor` 是抽象类。每个 `taskType` 需要注册一个构造函数，构造函数接收 `TaskExecutorDependencies`：

```java
import com.openjiuwen.core.controller.modules.TaskExecutor;
import com.openjiuwen.core.controller.schema.ControllerOutputChunk;
import com.openjiuwen.core.session.AgentSessionApi;
import java.util.Collections;
import java.util.Iterator;

agent.getController().addTaskExecutor("react", dependencies ->
        new TaskExecutor(dependencies) {
            @Override
            public Iterator<ControllerOutputChunk> executeAbility(
                    String taskId, AgentSessionApi session) {
                return Collections.emptyIterator();
            }

            @Override
            public PauseCheckResult canPause(String taskId, AgentSessionApi session) {
                return new PauseCheckResult(false, "示例执行器不支持暂停");
            }

            @Override
            public boolean pause(String taskId, AgentSessionApi session) { return false; }

            @Override
            public CancelCheckResult canCancel(String taskId, AgentSessionApi session) {
                return new CancelCheckResult(true, "可以取消");
            }

            @Override
            public boolean cancel(String taskId, AgentSessionApi session) { return true; }
        });
```

实际项目应使用注册回调中的 `dependencies` 创建执行器，不应自行构造空依赖替代真实的任务管理器。执行器的 `executeAbility` 应返回包含 `ControllerOutputChunk` 的迭代器，并在任务完成或失败时写出结构化输出。

## 运行

Controller 原生接口使用 `InputEvent` 和 `AgentSessionApi`：

```java
import com.openjiuwen.core.controller.schema.InputEvent;
import com.openjiuwen.core.session.AgentSessionApi;

AgentSessionApi session = new AgentSessionApi("controller-demo-001");
Object result = agent.invoke(
        InputEvent.fromUserInput("执行一个示例任务"),
        session
);
System.out.println(result);
```

要读取增量结果，可以直接使用 Controller 的 `stream`：

```java
var iterator = agent.getController().stream(
        InputEvent.fromUserInput("流式执行任务"),
        session,
        java.util.List.of(com.openjiuwen.core.session.stream.StreamMode.OUTPUT)
);
while (iterator.hasNext()) {
    System.out.println(iterator.next());
}
```

## 配置与限制

- `ControllerConfig` 可配置 `maxConcurrentTasks`、`scheduleInterval`、`taskTimeout`、`eventQueueSize`、`eventTimeout`、`enableTaskPersistence` 等字段。
- 当前 Java 门面中的 `ControllerAgent.configure` 和 `releaseSession` 尚未接通完整的 Rust 动态配置/释放流程；需要细粒度生命周期控制时，直接操作 `Controller` 和 `AgentSessionApi`。
- Controller 不会自动把一个普通 Java `ReActAgent` 变成 TaskExecutor；请显式注册执行器，或使用项目提供的适配器。
