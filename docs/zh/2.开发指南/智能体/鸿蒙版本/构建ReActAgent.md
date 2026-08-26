# 构建 ReActAgent（鸿蒙 / ArkTS）

`ReActAgent` 按照“思考（Reasoning）→ 行动（Acting）→ 观察（Observation）”循环工作：模型先根据用户问题决定是否调用工具，工具返回结果后再继续推理，直到生成最终答案或达到最大迭代次数。

本文以“天气查询助手”为例，展示在 HarmonyOS 应用里从 import 原生模块、创建 ReActAgent、注册工具到同步/流式调用的完整 ArkTS 组装过程。完成本示例后，你可以把天气工具替换为知识库检索、数据库查询或业务 HTTP 服务。

> 本文面向的桥接层是 `crates/openjiuwen-napi`（NAPI 模块 `libjiuwenrust_napi.so`）。ArkTS 与 Rust 之间以 JSON 字符串为边界协议；所有方法都是同步阻塞返回。Rust 原生异步接口的写法请参见 [Rust 原生版本 构建ReActAgent](../Rust原生版本/构建ReActAgent.md)。

## 应用设计流程

一次 ReAct 请求包含三个阶段：

1. **思考（Thought）**：模型读取用户问题和当前上下文，判断是否需要工具，并生成下一步计划。
2. **行动（Action）**：如果模型返回工具调用，Agent 根据工具名称和参数执行对应工具。
3. **观察（Observation）**：工具结果追加到上下文，Agent 再次调用模型；如果模型不再请求工具，则把模型内容作为最终答案。

因此，工具不是独立于 Agent 的旁路组件，而是 ReAct 循环中会被模型选择、执行并反馈的能力节点。

鸿蒙版本的典型组装顺序是：

1. 在模块 `oh-package.json5` 里声明对 `libjiuwenrust_napi.so` 的依赖；
2. 在 ArkTS 里 `import` 原生模块；
3. `createReActAgent` 创建 Agent 并拿到 agent id；
4. `configure` 注入模型连接配置与提示词模板；
5. `addTool` / `addCallbackTool` 注册工具（本地工具直接回调，或回调工具把执行抛回 ArkTS）；
6. `invoke` 同步执行，或 `stream` 流式输出增量。

## 前置准备：集成原生模块

### 1. 交叉编译 .so

在仓库根目录执行（Windows host，NDK 路径按实际 DevEco 安装位置替换）：

```bash
NDK="C:/ProgramFiles/Huawei/DevEcoStudio/sdk/default/openharmony/native"
export CC="$NDK/llvm/bin/clang.exe"
export CXX="$NDK/llvm/bin/clang++.exe"
export CC_aarch64_unknown_linux_ohos="$NDK/llvm/bin/clang.exe"
export CXX_aarch64_unknown_linux_ohos="$NDK/llvm/bin/clang++.exe"
export AR_aarch64_unknown_linux_ohos="$NDK/llvm/bin/llvm-ar.exe"
export CFLAGS_aarch64_unknown_linux_ohos="-target aarch64-linux-ohos --sysroot=$NDK/sysroot -D__MUSL__"
export CXXFLAGS_aarch64_unknown_linux_ohos="-target aarch64-linux-ohos --sysroot=$NDK/sysroot -D__MUSL__"
export CMAKE="$NDK/build-tools/cmake/bin/cmake.exe"
export CMAKE_aarch64_unknown_linux_ohos="$NDK/build-tools/cmake/bin/cmake.exe"
export NINJA_aarch64_unknown_linux_ohos="$NDK/build-tools/cmake/bin/ninja.exe"
export CMAKE_GENERATOR=Ninja

cargo build --target aarch64-unknown-linux-ohos -p openjiuwen-napi
```

产物为 `target/aarch64-unknown-linux-ohos/debug/libjiuwenrust_napi.so`（release 同理）。`.cargo/config.toml` 已配置 NDK linker/ar/rustflags，`aws-lc-sys` 经 DevEco cmake+ninja+NDK clang 构建（首次较慢，之后缓存）。

### 2. 放置 .so 到 DevEco 模块

DevEco 只扫描 `entry/libs/<abi>/` 下的预置 .so（**不是** `src/main/cpp/libs/`）。把 .so 复制到：

```
entry/libs/arm64-v8a/libjiuwenrust_napi.so
```

并在 `entry/oh-package.json5` 的 `libs` 里声明（DevEco 才会打包进 HAP）：

```json5
{
  "name": "entry",
  // ...
  "module": {
    // ...
  }
}
```

具体打包与签名流程参见 [鸿蒙构建/集成](../../基础功能/鸿蒙版本/集成与构建.md)。

### 3. 声明 import

```typescript
import jiuwen from 'libjiuwenrust_napi.so';
```

`jiuwen` 即原生模块导出的对象，上面挂着 `createReActAgent` / `configure` / `invoke` / `stream` / `addTool` / `addCallbackTool` 等方法。模型配置建议走应用层环境变量或 `AppStorage`，不要硬编码 API Key。

## 创建 ReActAgent

`createReActAgent(cardJson)` 接收 `AgentCard` 的 JSON 字符串，返回 agent id（一个字符串，后续方法都用它索引）。空配置的模型会在 `invoke` 时返回 `MODEL_SERVICE_CONFIG_ERROR`。

```typescript
const agentId = jiuwen.createReActAgent(JSON.stringify({
  id: 'weather-react-agent',
  name: 'Weather ReAct Agent',
  description: '通过工具查询天气并生成回答',
  inputParams: {
    type: 'object',
    properties: { query: { type: 'string' } },
    required: ['query'],
  },
})) as string;
```

## 配置模型和提示词

`configure(agentId, configJson)` 重建 Prompt Builder 与上下文引擎，并清掉已缓存的模型实例。`configure_model_client` 同时设置 provider、API 地址、API Key、模型名称与 TLS 校验：

```typescript
const provider = 'OpenAI';
const apiKey = AppStorage.get<string>('API_KEY') ?? '';
const apiBase = AppStorage.get<string>('API_BASE') ?? '';
const modelName = 'gpt-4o-mini';

jiuwen.configure(agentId, JSON.stringify({
  model_client_config: {
    provider,
    api_key: apiKey,
    api_base: apiBase,
    model_name: modelName,
    tls_verify: true,
  },
  max_iterations: 6,
  prompt_template: [
    { role: 'system', content: '你是天气助手，需要时调用 get_weather。' },
  ],
}));
```

返回的 JSON 字符串通常是 `{"code":0,"data":...}` 的成功信封；失败时是 `{"code","message","result_type":"error"}`。建议统一用 `JSON.parse` 解析后检查 `result_type`。

## 注册工具

### 本地工具（Rust 侧执行）

`addTool(agentId, toolCardJson)` 把一个 `ToolCard` 注册到 Agent 的能力管理器。Rust 侧根据 `mode` 字段决定执行方式：`LocalFunction` / `RestfulApi` / MCP 工具。这是和 Java/JNI 版本一致的工具卡片结构：

```typescript
jiuwen.addTool(agentId, JSON.stringify({
  type_group: 'weather',
  name: 'get_weather',
  description: '查询指定城市的天气',
  mode: 'local_function',
  params: {
    type: 'object',
    properties: { city: { type: 'string', description: '城市名称' } },
    required: ['city'],
  },
}));
```

注意：`mode: 'local_function'` 的工具需要 Rust 侧已注册同名实现（如内置工具或通过插件机制注入的 `LocalFunction`）。如果工具逻辑在 ArkTS 侧，请用下面的回调工具。

### 回调工具（执行抛回 ArkTS）

`addCallbackTool(agentId, toolCardJson, arkTsFn)` 把工具执行回调抛回 ArkTS 主线程执行。这是鸿蒙版本的特色：ArkTS 提供一个回调函数，Rust 在 ReAct 循环里命中该工具时，通过 `napi_threadsafe_function`（tsfn）切回主线程调用它，再把结果回送循环继续推理。

```typescript
jiuwen.addCallbackTool(
  agentId,
  JSON.stringify({
    type_group: 'weather',
    name: 'get_weather',
    description: '查询指定城市的天气',
    mode: 'callback',
    params: {
      type: 'object',
      properties: { city: { type: 'string' } },
      required: ['city'],
    },
  }),
  (inputsJson: string) => {
    // 在 ArkTS 主线程执行，返回工具结果 JSON 字符串
    const inputs = JSON.parse(inputsJson);
    const city = inputs.city ?? '未知城市';
    return JSON.stringify({ city, condition: '晴', temperature: '22℃' });
  },
);
```

> 死锁约束（重要）：回调工具的 ArkTS 回调 **只在异步/流式路径** 安全。`invoke`（同步）走 `block_on` 在主线程上驱动循环，此时若命中回调工具，tsfn 的 `call_js_cb` 需要主线程空闲才能跑——主线程正被 `invoke` 占用 → 死锁。因此回调工具配合 `stream` 使用，或用 `local_function` 走纯 Rust 执行避免跨线程。详见 [集成与构建](../../基础功能/鸿蒙版本/集成与构建.md)。

## 非流式运行

`invoke(agentId, inputsJson)` 接收 JSON 输入，约定用户问题放在 `query` 字段；可选的 `conversation_id` 复用会话。返回值是一个 JSON 字符串：成功时是 `{"output":"...","result_type":"answer"}`，失败时是 `{"code","message","result_type":"error"}`。

```typescript
const resultStr = jiuwen.invoke(agentId, JSON.stringify({
  query: '北京今天的天气怎么样？',
  conversation_id: 'weather-demo-001',
})) as string;
const result = JSON.parse(resultStr);

if (result.result_type === 'answer') {
  console.log('最终答案：', result.output);
} else if (result.result_type === 'error') {
  console.error('执行失败：', result.message);
}
```

例如用户输入“查询北京今天的天气”，当工具返回晴天和温度后，最终输出可以是：

```text
北京今天晴，气温 22℃。适合外出，建议根据体感温度适当增减衣物。
```

也可以用 `Runner` 管理 Agent 所有权：`runnerRunAgent(workflowKey, inputsJson)` 与 `runnerRunAgentStreaming` 走全局 Runner，适合多 Agent 编排（参见 [构建 ControllerAgent](构建ControllerAgent.md)）。先用 `runnerGenerateWorkflowKey(workflowId, workflowVersion)` 生成 workflowKey。

## 流式运行

`stream(agentId, query, convId, onChunk)` 把 ReAct 循环的增量结果推回 ArkTS。`onChunk(type, payload)` 通过 tsfn 在 ArkTS 主线程回调，每个 chunk 是 `{"type","payload"}`：

```typescript
jiuwen.stream(
  agentId,
  '查询上海天气',
  'weather-demo-002',
  (type: string, payload: string) => {
    // type 如 'text' / 'tool_call' / 'stream_end' 等
    console.log(`[${type}] ${payload}`);
  },
);
```

流式调用是异步的：Rust 侧在 tokio worker 上 drain `OutputSchema` 流，经 `napi_call_threadsafe_function` 推回主线程的 `onChunk`；循环结束后 `napi_release_threadsafe_function` 释放 tsfn。ArkTS 侧不需要主动停止——`stream_end` 帧表示本轮结束。

回调工具在流式路径里是安全的：主线程在 `stream` 调用后已返回，循环在 worker 上跑，命中回调工具时 tsfn 能正常切回主线程执行 ArkTS 回调。

## 运行生命周期和注意事项

- 原生模块在 `import` 时由 NAPI 运行时调用 `module_init` 注册所有方法，并注册一个 env-teardown 清理钩子；ArkTS 环境销毁时，所有 ReAct/Controller/MCP/A2A 等句柄会被 drain，对应的 Rust 资源释放。
- 模型只在第一次调用时懒加载；缺少 `model_client_config` 会在 `invoke` 时返回 `MODEL_SERVICE_CONFIG_ERROR`（错误信封 `code` 对应核心错误码）。
- `max_iterations` 限制模型与工具之间的循环，设置过小可能导致任务未完成（默认 5）。
- 工具实例需要保留在 Agent 能力管理器中；仅构造 `ToolCard` 不会提供实际执行逻辑——`local_function` 需要 Rust 侧实现，`callback` 需要传入 ArkTS 回调。
- 使用同一个 `conversation_id` 可以让上下文引擎和检查点恢复历史。
- 不要把 API Key 写入源码或日志，优先使用 `AppStorage` 与密钥管理服务。
- 跨线程：`invoke`/`stream` 内部用全局 `TOKIO_RUNTIME`；ArkTS 主线程不要在回调里再同步调用同一个 Agent 的 `invoke`（会嵌套 block_on）。

## 完整示例

下面的示例把配置、工具注册和调用串成一条可复制的主流程。`get_weather` 用回调工具，执行逻辑在 ArkTS 侧：

```typescript
import jiuwen from 'libjiuwenrust_napi.so';

@Entry
@Component
struct WeatherAgentPage {
  private agentId: string = '';

  aboutToAppear() {
    // 1. 创建 Agent
    this.agentId = jiuwen.createReActAgent(JSON.stringify({
      id: 'weather-react-agent',
      name: 'Weather ReAct Agent',
      description: '通过工具查询天气并生成回答',
    })) as string;

    // 2. 配置模型与提示词
    jiuwen.configure(this.agentId, JSON.stringify({
      model_client_config: {
        provider: 'OpenAI',
        api_key: AppStorage.get<string>('API_KEY') ?? '',
        api_base: AppStorage.get<string>('API_BASE') ?? '',
        model_name: 'gpt-4o-mini',
        tls_verify: true,
      },
      max_iterations: 6,
      prompt_template: [
        { role: 'system', content: '你是天气助手，需要时调用 get_weather。' },
      ],
    }));

    // 3. 注册回调工具
    jiuwen.addCallbackTool(
      this.agentId,
      JSON.stringify({
        type_group: 'weather',
        name: 'get_weather',
        description: '查询城市天气',
        mode: 'callback',
        params: {
          type: 'object',
          properties: { city: { type: 'string' } },
          required: ['city'],
        },
      }),
      (inputsJson: string) => {
        const inputs = JSON.parse(inputsJson);
        const city = inputs.city ?? '未知城市';
        return JSON.stringify({ city, condition: '晴', temperature: '22℃' });
      },
    );
  }

  build() {
    Column() {
      Button('查询北京天气')
        .onClick(() => {
          // 4. 流式调用（回调工具在流式路径安全）
          jiuwen.stream(
            this.agentId,
            '查询北京今天的天气',
            'weather-demo-001',
            (type: string, payload: string) => {
              console.log(`[${type}] ${payload}`);
            },
          );
        });
    }
  }
}
```

RESTful API 工具和 MCP 工具只需要替换 `addTool` 的 `mode` 与配置字段；MCP 客户端用 `mcpCreate` / `mcpConnect` / `mcpListTools` 单独管理生命周期，再把工具卡片注册到 Agent。
