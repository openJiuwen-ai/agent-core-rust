# 计划：给 demo_napi_hap 加 ArkTS 流式聊天界面

## 目标
在 demo app 里用 ArkTS 写一个基于 openjiuwen-napi 的 ReAct agent 聊天界面，对标豆包/千问：流式打字机回复、消息气泡左右分布、底部输入栏。agent 连通义千问 DashScope（真 LLM，真能对话）。

## 关键契约（已调研确认）
- ReAct agent 调用链：`createReActAgent(id,name,desc)` → `configure(agentId, configJson)` → `stream(agentId, inputsJson, convId?, onChunk)`。**不需要 `modelCreate`**——configJson 内嵌 `model_client_config`，agent 首次调 LLM 时惰性建 Model。
- `stream` 立即返回 `{"result_type":"started"}`，chunk 经 tsfn 回调 `onChunk(type, payloadJson)` 在主线程执行（可安全改 @State）。
- 帧类型：
  - `llm_output` → `payload.content`（逐 token，累加到最后一条气泡 = 打字机效果）
  - `answer` → `payload.output`（完整答案，用于覆盖校正）
  - `error` → `payload.output`（错误信息）
  - `stream_end` → 结束（payload `{}`）
  - `llm_reasoning` / `tool_call` / `tool_result` / `llm_usage` → 第一版忽略/折叠
- 同步 fallback：`invoke` → `{"output":"完整文本","result_type":"answer"}`（流式失败时可降级，但默认走流式）。
- DashScope 配置：`model_provider:"DashScope"`、`api_base:"https://dashscope.aliyuncs.com/compatible-mode/v1"`、`model_name:"qwen-plus"`、`model_client_config:{client_provider:"DashSeek",api_key,api_base}`、`max_iterations:8`、`prompt_template:[{role:"system",content:"你是 JiuwenNapi 助手…"}]`。

## 文件改动清单（全在 `crates/openjiuwen-napi/examples/demo_napi_hap/`，openjiuwen-napi 范围，无需批准）

### 新增文件
1. **`entry/src/main/ets/config/LocalConfig.ets`**（gitignore，含 api_key）
   ```typescript
   export const API_BASE = 'https://dashscope.aliyuncs.com/compatible-mode/v1';
   export const API_KEY = 'sk-xxxxxxxx';        // 用户填，本地不提交
   export const MODEL_NAME = 'qwen-plus';
   export const MODEL_PROVIDER = 'DashScope';
   export const AGENT_ID = 'chat-agent-1';
   export const SYSTEM_PROMPT = '你是 JiuwenNapi 助手，基于 openjiuwen-core 的 ReAct agent。简洁、友好、中文回答。';
   ```
   → 加进 demo `.gitignore`：`/entry/src/main/ets/config/LocalConfig.ets`

2. **`entry/src/main/ets/model/Types.ets`**
   - `interface ChatMessage { role: 'user'|'assistant'; text: string; streaming: boolean; ts: number; }`
   - `function extractChunkText(type_: string, payloadJson: string): { text: string; mode: 'append'|'replace'|'error'|'end'|'ignore' }`
     - `llm_output` → 解析 `payload.content`，mode='append'
     - `answer` → 解析 `payload.output`，mode='replace'
     - `error` → 解析 `payload.output`，mode='error'
     - `stream_end` → mode='end'
     - 其余 → mode='ignore'
   - `function buildAgentConfig(): string` — 组装 ReActAgentConfig JSON（用 LocalConfig 常量）

3. **`entry/src/main/ets/components/MessageBubble.ets`**
   - `@Component struct MessageBubble` + `@Prop msg: ChatMessage`
   - 用户气泡靠右（紫色 `#6D5DFB`），助手靠左（深灰 `#1E293B`），用 `Blank().layoutWeight(1)` 占位实现左右分布
   - 流式中显示光标 `▌`（`msg.streaming` 为真时）
   - `.maxWidth('78%')`、圆角 14、padding 12

4. **`entry/src/main/ets/pages/Chat.ets`**（新主页，@Entry）
   - `@State messages: ChatMessage[]`、`@State inputText: string`、`@State busy: boolean`、`@State status: string`
   - `aboutToAppear`：`createReActAgent` + `configure`（一次性建好 agent）
   - `send()`：push 用户气泡 + 空 assistant 气泡(streaming=true) → 调 `jiuwen.stream(..., onChunk)` → onChunk 里按 mode 更新最后一条气泡（append 累加 / replace 覆盖 / error 显示 / end 标记完成 + busy=false）
   - `@State` 数组元素更新用重新赋值整个元素 `this.messages[i] = {...last, text: newText}`（ArkTS V1 触发刷新的安全写法）
   - `Scroller` + `scrollEdge(Edge.Bottom)` 滚到底（setTimeout 50ms 让布局更新）
   - 布局：顶栏（标题+状态）→ `List`(layoutWeight 1) → 底部输入栏（TextInput layoutWeight 1 + 发送按钮）
   - 暗色主题（inline hex：底 `#0B1220`/`#0F172A`，气泡 `#1E293B`/`#6D5DFB`，文字 `#F8FAFC`/`#E2E8F0`）
   - `ForEach` keyGenerator = `${index}:${msg.ts}`（必填）

### 修改文件
5. **`entry/src/main/ets/entryability/EntryAbility.ets`**：`loadContent('pages/Index')` → `loadContent('pages/Chat')`（聊天当主页）。TAG 改 `JiuwenNapiChat`。
6. **`entry/src/main/resources/base/profile/main_pages.json`**：加 `"pages/Chat"`：`{"src":["pages/Index","pages/Chat"]}`（Index 留着作 M1 spike 备查，但不作入口）。
7. **`entry/src/main/module.json5`**：加 `requestPermissions: [{"name":"ohos.permission.INTERNET","reason":"$string:module_desc","usedScene":"调用 LLM 完成对话"}]`（agent 连 LLM 必需联网权限）。
8. **`entry/src/main/resources/base/element/string.json`**：补 INTERNET 权限 reason 用的字符串 key（或复用 module_desc）。
9. **`.gitignore`**（demo 级）：加 `/entry/src/main/ets/config/LocalConfig.ets`。

## 不改的部分
- `index.d.ts`（82 方法已齐，stream/createReActAgent/configure 都在）
- `Index.ets`（保留 M1 spike，不动）
- Rust 代码 / core / jni（全部不碰）
- 签名（`build-profile.json5.signed` 已就绪）

## 验证步骤
1. 用户填 `LocalConfig.ets` 里的 `API_KEY`（sk-xxx）。
2. `rm -rf entry/build/default/intermediates/{libs,stripped_native_libs}` + `cp build-profile.json5.signed build-profile.json5`。
3. `hvigorw assembleHap`（PowerShell 设 DEVECO_SDK_HOME/JAVA_HOME）。
4. `hdc bm uninstall` → `hdc install <signed.hap>` → `aa start`。
5. `hilog -x | grep JiuwenNapiChat` 看 agent init / stream started / chunk / stream_end。
6. 界面验证：输入"你好"→ 看到逐字流式回复 + 完成后光标消失。失败则 hilog 抓 error 帧。

## 待用户确认事项
- **API_KEY**：我无法替你填 DashScope 的 sk-key。计划写完后我会留 `API_KEY = 'sk-xxx'` 占位，你填好后我再构建安装。或你把 key 给我我直接填进 LocalConfig（本地文件，gitignore，不提交）。

## 实施结果（2026-08-25 真机验证通过）

聊天界面已落地并在真机上端到端跑通：ArkTS 聊天 UI → NAPI 桥 → Rust ReAct agent → DashScope/qwen3.5-122b-a10b → tsfn 逐 token 流回 ArkTS。

### 落地文件
- `entry/src/main/ets/config/LocalConfig.ets`（gitignore）— API_KEY/API_BASE/MODEL_NAME/MODEL_PROVIDER/buildAgentConfig()
- `entry/src/main/ets/model/Types.ets` — ChatMessage/ChatTraceItem/parseChunk（帧→模式映射）
- `entry/src/main/ets/components/MessageBubble.ets` — 左右气泡 + 折叠思考/工具 trace + 流式光标 ▌
- `entry/src/main/ets/pages/Chat.ets` — @Entry 主页：aboutToAppear 建 agent+configure+探针；send→stream→handleChunk（append/replace/error/end/ignore+trace）
- `entry/src/main/module.json5` — 加 `ohos.permission.INTERNET`
- `entry/src/main/resources/base/element/string.json` + AppScope — 显示名 JiuwenNapiAdd→JiuwenNapi

### 过程中修复的两个关键 bug
1. **NAPI `extract_string` 截断最后一字节**（根因）— OHOS `libace_napi.z.so` 的 `napi_get_value_string_utf8` 第一趟返回的 `needed` **不含 NUL**（与标准 node-api 偏差），原代码按"含 NUL"分配恰好 `needed` 字节 → 第二趟无 NUL 位 → 写入 `needed-1` 字符 → JSON 末尾 `}` 被切 → `configure`/`modelCreate` serde 报 `EOF while parsing an object at column N`（N=len-1）→ agent 配置失败 → `ensure_llm` 失败 → stream worker `let _ =` 吞错 → 10ms 退出只发 `stream_end`。修复：`helpers::extract_string` 分配 `needed+1` 字节（两种约定都安全）+ 截断到 `written`。详见 `memory/ohos-napi-extract-string-truncation.md`。
2. **`ModelClientConfig.client_id` 必填** — core 的 `ModelClientConfig.client_id` 是 `pub client_id: String`（**无 `#[serde(default)]`**），JSON 缺该字段 serde 报 `missing field 'client_id'`（截断修复后错误从 EOF 变成此）。core 不改（用户约束），在 `LocalConfig.ets` 的 `clientConfig`/`model_client_config` 内补 `client_id: AGENT_ID+'-client'`。`probeModelCreate` 返回 `{"handle":"model_1"}` 即成功。

### Rust→hilog 桥
- `crates/openjiuwen-napi/src/napi_log.rs`（新增，`target_env="ohos"` 门控）— `register_hilog_logger()` 在 `module_init` 调，`log::Log` impl 经 `OH_LOG_Print`（libhilog_ndk.z.so）转发。tag `JiuwenNapiRust`（区别 ArkTS 的 `JiuwenNapiChat`），`set_max_level(Trace)`。之前 Rust 侧错（如 react_loop_stream Err）无 hilog 可见，全靠 `modelCreate` 探针回传错误才定位到根因。

### .so 重建（Windows）
- 之前误判"Windows 应用策略阻止 .so 重编"实为缺 `AR`/`CMAKE` 环境变量。完整 env 见 `memory/ohos-napi-so-recompile.md`。`cargo build --target aarch64-unknown-linux-ohos --release` ~2m12s 产出 22MB .so → cp 进 `entry/libs/arm64-v8a/` → 清 `intermediates/{libs,stripped_native_libs}` → `hvigorw assembleHap`。

### 真机日志（验证）
- `probeModelCreate: result={"handle":"model_1"}`（Model 建成功）
- `probeEndpoint: status=200`（DashScope 直连 OK）
- 用户发"你好"后完整流：
  - 多帧 `llm_reasoning`（思考过程，进折叠 trace）
  - 多帧 `llm_output`（`content` 逐 token："你好！我是 J"→"iuwenN"→"api 助手，"→"有什么可以帮你的"→"吗？"）
  - `llm_usage`（input 65/output 405/total 470 tokens）
  - `answer`（`output="你好！我是 JiuwenNapi 助手，有什么可以帮你的吗？"`）
  - `stream_end`
- 截图：暗色主题气泡布局，对标豆包/千问。

### 已知后续项
- `LocalConfig.ets` 内 API_KEY 硬编码本地（gitignore，不提交）；正式版应改 `@ohos.data.preferences` 或 KeyStore 托管。
- 同步 `invoke` 路径配回调工具会死锁（tsfn 平台约束，见 tasks.md 4.2/8.x）；聊天走异步 `stream` 路径，不受影响。
