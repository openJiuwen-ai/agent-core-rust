# openjiuwen_py.tool.ToolCard

[模块总览](../tool.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/tool/base.py`。

## 签名

```python
class ToolCard:
    def __init__(
        self,
        id: str | None = None,
        name: str = "",
        description: str = "",
        input_params: Any = None,
        properties: dict | None = None,
        *,
        exposure: ToolExposure | str = ToolExposure.DIRECT,
        parallel_safe: bool = True,
        stateless: bool = False,
        idempotent: bool = False,
        timeout_ms: int | None = None,
    ) -> None: ...

    def to_wire(self) -> dict: ...
    @classmethod
    def from_wire(cls, data) -> ToolCard: ...
    def model_dump(self) -> dict: ...
    def tool_info(self) -> dict: ...
```

**默认值**：`id` 缺省生成 32 位无横线 hex；`input_params` 缺省 `{}`；`properties` 缺省 `{}`。

**wire 形状**（core `tools::tool_card::ToolCard`）：`id` / `name` / `description` / `input_params` / `parameters` / `properties` / `parallel_safe` / `timeout_ms`（显式配置或存在 `properties.resilience.timeout_s` 时写出，运行时默认 300s、硬上限 3600s）。`input_params` 是 core `ToolCard` 的字段名，`parameters` 是 core `ToolInfo` 的字段名，两者写同一份 schema——否则把卡片直接传给 `Vec<ToolInfo>` 型入口（如 `Model.invoke(tools=...)`、`ModelContext.set_tools`）时 schema 会被静默丢成 `{}`。`from_wire` 两个键都认。`parallel_safe` 会透传进 core 用于并发工具调用栅栏（`parallel_safe=False` 独占执行）；`exposure` / `stateless` / `idempotent` 保留在 Python 对象上。

**`tool_info()`**：OpenAI `tools` 条目形状（`type` / `name` / `description` / `parameters`），`name` 为空时回退到 `id`。

字段 `exposure` 保留 `ToolExposure` 枚举身份，也支持与 `"direct"`、`"deferred"` 字符串比较。对 [LocalFunction](local_function.md) 而言，默认空参数声明仅接受无参调用。

## 并发与文件路径

`properties["resource_key"]` 为非空白字符串时，同一批次内使用该键的工具按调用顺序运行。省略该键时，`read_file`、`write_file` 和 `edit_file` 按字符串参数 `file_path` 分组。调度器去掉首尾空白、展开 `~`、取规范化的绝对路径，再按当前系统的大小写规则比较。例如 `dir/../a` 与 `a` 共享资源。这个比较不会访问文件系统以解析符号链接。

`AbilityManager.execute`、`ReActAgent.invoke` 和 `ReActAgent.stream` 在分组时检查资源。若前置回调改写工具名或参数，派发时会按最终目标重新检查。此规则只控制调度，不改写传给工具的路径。
