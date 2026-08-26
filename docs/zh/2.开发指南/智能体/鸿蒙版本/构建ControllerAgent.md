# 构建 ControllerAgent（鸿蒙 / ArkTS）

`ControllerAgent` 在 ReActAgent 之上加了事件队列、任务调度和任务执行器：它把一次请求拆成多个可并行的子任务，交给 `TaskExecutor` 执行，再把各子任务结果汇成最终输出。典型场景是多步规划、工具并行、外部 Agent 委派。

本文面向 `crates/openjiuwen-napi`（NAPI 模块 `libjiuwenrust_napi.so`）的 ArkTS 调用面。Rust 原生异步接口写法请参见 [Rust 原生版本 构建ControllerAgent](../Rust原生版本/构建ControllerAgent.md)。

## 创建 ControllerAgent

`createControllerAgent(cardJson, configJson)` 创建一个 Controller Agent 并注册到全局注册表，返回 agent id。`configJson` 可选地内嵌 `react_config`——控制器内置一个 `ReactTaskExecutor`，会用这份 ReAct 配置驱动子任务的 ReAct 循环（默认任务类型 `react`）。

```typescript
import jiuwen from 'libjiuwenrust_napi.so';

const agentId = jiuwen.createControllerAgent(
  JSON.stringify({
    id: 'navi-controller',
    name: 'Navi Controller',
    description: '多步规划与并行工具调度',
  }),
  JSON.stringify({
    max_concurrent_tasks: 4,
    react_config: {
      model_client_config: {
        provider: 'OpenAI',
        api_key: AppStorage.get<string>('API_KEY') ?? '',
        api_base: AppStorage.get<string>('API_BASE') ?? '',
        model_name: 'gpt-4o-mini',
        tls_verify: true,
      },
      max_iterations: 6,
      prompt_template: [
        { role: 'system', content: '你是规划助手，把任务拆成可并行的子任务。' },
      ],
    },
  }),
) as string;
```

`react_config` 给定时，内置 `ReactTaskExecutor` 自动挂载到默认任务类型 `react`，无需再单独调 `addTaskExecutor`。如果控制器要调度别的任务类型，参考下面的执行器部分。

## 同步与流式调用

`controllerInvoke(agentId, inputsJson)` 返回控制器的最终输出（一个完整的 `ControllerOutput` JSON 字符串，未做归并）；`controllerStream(agentId, inputsJson)` 返回一个 `ControllerOutputChunk` 数组的 JSON 字符串，每项含 `index`/`type`/`controller_payload`/`last_chunk`。

```typescript
// 同步
const outStr = jiuwen.controllerInvoke(agentId, JSON.stringify({
  query: '查一下北京和上海的天气，对比后给建议',
  conversation_id: 'ctrl-001',
})) as string;
const out = JSON.parse(outStr);
console.log('最终输出：', JSON.stringify(out));

// 流式
const chunksStr = jiuwen.controllerStream(agentId, JSON.stringify({
  query: '查一下北京和上海的天气，对比后给建议',
})) as string;
const chunks = JSON.parse(chunksStr) as Array<{
  index: number;
  type: string;
  controller_payload: object;
  last_chunk: boolean;
}>;
for (const c of chunks) {
  if (c.last_chunk) {
    console.log('最终块：', JSON.stringify(c.controller_payload));
  }
}
```

> 鸿蒙版本的 `controllerStream` 是 **同步一次性返回全部 chunk 的 JSON 数组**（在内部 `block_on` 把流跑完），不是 tsfn 推送。如果你需要边产边消费的流式，用 ReActAgent 的 `stream` 或把控制器交给 `Runner::runAgentStreaming`。

## 内置执行器与自定义执行器

控制器默认带一个 `ReactTaskExecutor`（当 `react_config` 给定时）。它把每个子任务当成一次 ReAct 循环跑，工具复用控制器的 `BaseAbilityManager`——所以 `addTool` / `addCallbackTool` 注册的工具，子任务里也能命中。

```typescript
jiuwen.addCallbackTool(
  agentId,
  JSON.stringify({
    type_group: 'weather',
    name: 'get_weather',
    description: '查询城市天气',
    mode: 'callback',
    params: { type: 'object', properties: { city: { type: 'string' } }, required: ['city'] },
  }),
  (inputsJson: string) => {
    const inputs = JSON.parse(inputsJson);
    return JSON.stringify({ city: inputs.city, condition: '晴', temperature: '22℃' });
  },
);
```

> 自定义 ArkTS 执行器（`addTaskExecutor` / `setEventHandler`）**本里程碑未提供**。原因是 tsfn 死锁约束：自定义执行器需要把任务调度事件回调到 ArkTS，而 `controllerInvoke`/`controllerStream` 同步 `block_on` 在主线程，tsfn 的 `call_js_cb` 需要主线程空闲——会死锁。等异步路径（tsfn 推送版 `controllerStream`）落地后再补。

## 获取卡片与销毁

```typescript
const cardStr = jiuwen.controllerGetCard(agentId) as string;
// {"id","name","description"} 或 {} (未找到)

jiuwen.controllerDestroy(agentId);
```

`controllerDestroy` 从注册表移除并释放底层资源；对未知名 id 调用是幂等的。

## 运行生命周期和注意事项

- `createControllerAgent` 内部会用 `react_config`（若有）构造 `ReactTaskExecutor` 并 `add_task_executor` 到默认任务类型 `react`。
- 子任务复用控制器的工具能力管理器；给控制器 `addTool` 即对全部子任务生效。
- 同步 `controllerInvoke` 会 `block_on` 跑完整个事件队列；ArkTS 主线程在调用期间被占用，不要在回调里再同步调同一个控制器的 `invoke`。
- A2A 客户端可作为控制器的一个委派出口：用 `a2aCreate` 建客户端，把目标 Agent 当成一个外部工具调用（`a2aSendMessage` / `a2aSendStreamingStart`）。
