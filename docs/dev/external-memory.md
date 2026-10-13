# 外部记忆插件

`main` 上的外部记忆走 `memory::external::MemoryProvider`。动态库由记忆层调用 `plugin` 加载。

## 组成

- `plugins/memory/jiuwen`：`jiuwen_memory` 动态库，导出 `plugin_entry`，种类是 `PluginKind::Memory`。
- `memory::external::PluginMemoryProvider`：由记忆层调用 `plugin` 加载该动态库，并实现 `MemoryProvider`。
- `memory::external::InMemoryMemoryProvider` / `HttpMemoryProvider`：进程内后端和通用 HTTP 后端。
- `agents::MemoryRail`：在 ReAct 调用前初始化，模型调用前把召回内容写入请求，调用后同步这一轮对话，并注册 `external_memory_search` 与 `external_memory_remember`。

## 启用插件

`plugin.json` 的 `plugins.installs.memory.jiuwen_memory.installPath` 指向编译产物。`.openjiuwen.json` 把 `plugins.memory` 设为 `jiuwen_memory`。

```text
cargo build -p jiuwen_memory --release
cargo run -p openjiuwen-core --example memory_react -- --plugin
```

不带 `--plugin` 时，示例使用进程内 provider，不需要动态库。
