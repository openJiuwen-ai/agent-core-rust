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
        parallel_safe: bool | None = None,
        stateless: bool = False,
        idempotent: bool = False,
        call_timeout: float | None = ...,
        timeout_ms: int | None = None,
    ) -> None: ...

    def to_wire(self) -> dict: ...
    @classmethod
    def from_wire(cls, data) -> ToolCard: ...
    def model_dump(self) -> dict: ...
    def tool_info(self) -> ToolInfo: ...
```

**默认值**：`id` 缺省生成 32 位无横线 hex；`input_params` 缺省 `{}`；`properties` 缺省 `{}`。

`call_timeout` 接受正的有限秒数，默认 300 秒，显式 `None` 使用框架兜底值 3600 秒。省略时保留旧版 `timeout_ms` 或 `properties.resilience.timeout_s` 的含义。显式正数可以超过兜底值。跨 FFI 时向上取整到毫秒。

`parallel_safe` 省略或为 `None` 时沿用 `properties["parallel_safe"]`，两处均未指定时默认为 `True`。显式顶层值优先。Python 工具卡将 `"false"`、`"off"` 和 `"0"` 解析为 `False`，无法识别的值会抛出 `ValueError`。直接传给 Rust 桥的原始字典请使用布尔值。

`to_wire()` 同时写出 `input_params` 和 `parameters`，分别供 Rust 的工具卡及模型工具描述使用。`parallel_safe` 在 Python 侧仍是顶层字段，绑定层将它转换为 Core 调度选项。`exposure`、`stateless`、`idempotent` 保留在 Python 对象上。`ToolInfo` 同时支持属性读取和字典取值。

**`tool_info()`**：OpenAI `tools` 条目形状（`type` / `name` / `description` / `parameters`），`name` 为空时回退到 `id`。

字段 `exposure` 保留 `ToolExposure` 枚举身份，也支持与 `"direct"`、`"deferred"` 字符串比较。对 [LocalFunction](local_function.md) 而言，默认空参数声明仅接受无参调用。

## 并发与文件路径

`properties["resource_key"]` 为非空白字符串时，同一批次内使用该键的工具按调用顺序运行。省略该键时，`read_file`、`write_file` 和 `edit_file` 按字符串参数 `file_path` 分组。调度器去掉首尾空白、展开 `~`、取规范化的绝对路径，再按当前系统的大小写规则比较。例如 `dir/../a` 与 `a` 共享资源。这个比较不会访问文件系统以解析符号链接。

`AbilityManager.execute`、`ReActAgent.invoke` 和 `ReActAgent.stream` 在分组时检查资源。若前置回调改写工具名或参数，派发时会按最终目标重新检查。此规则只控制调度，不改写传给工具的路径。
