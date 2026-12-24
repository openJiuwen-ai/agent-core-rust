# openjiuwen_py.tool.LocalFunction

[模块总览](../tool.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/tool/base.py`。

## 签名

```python
class LocalFunction(Tool):
    def __init__(self, card: ToolCard, func: Callable[..., Any], render: Callable | None = None) -> None: ...
    async def invoke(self, inputs: dict | None = None, **kwargs) -> Any: ...
    async def stream(self, inputs: dict | None = None, **kwargs) -> AsyncIterator[Any]: ...
```

**传参约定**（与 openjiuwen 一致）：`invoke` 用 `func(**inputs)` 按签名解包；`func` 可以是同步或 async，返回 awaitable 时会被 await。

## 参数校验

直接调用、`AbilityManager.execute` 和 Agent 的 `invoke` / `stream` 共用校验逻辑。校验失败时不会进入函数体。

- 默认的 `input_params={}` 只接受无参调用。使用 `properties` 声明参数，允许额外关键字时显式设置 `additionalProperties=True`。函数签名仍须接受这些关键字。
- `"200"` 可以转为整数 `200`，`"abc"` 不能用作数值。字符串字段拒绝数字。数值字段拒绝布尔值和非有限数。可选字段可使用空默认值，显式传入的 `null` 仍须符合类型声明。`skip_none_value=True` 会先去掉值为 `None` 的顶层输入。
- 支持部分 JSON Schema 约束，包括类型、必填项、默认值、额外字段策略、枚举、常量、数值范围、字符串长度与模式、数组长度和元素校验。省略且未声明默认值的可选参数由函数签名决定。
- `enum` 与 `const` 校验经过类型转换和默认值填充后的参数。对象和数组按内容递归比较，布尔值与数字不同，例如 `[true]` 无法通过 `"const": [1]` 的校验。
- 直接调用时，`openjiuwen_py.tool.ValidationError` 的错误码为 `189001`（校验）或 `189002`（格式化阶段发现未声明字段）。签名绑定失败抛出 `TypeError`。托管调用将这些异常交给工具异常钩子，`openjiuwen.tool_dispatched` 为 `False`。

托管调用在线程池中执行同步函数。超时会结束等待，已在线程中运行的函数仍可能继续执行。

`render(output)` 定制模型读取的文本，原始结果保留给工具调用方和回调。渲染器报错时使用默认文本，工具不会再次执行。

**`stream`**：默认把 `invoke` 结果作为单个分片产出。

## 示例

```python
from openjiuwen_py.tool import LocalFunction, ToolCard

def run_code(code: str) -> dict:
    return {"code": code}

schema = {"type": "object", "properties": {"code": {"type": "string"}}, "required": ["code"]}
tool = LocalFunction(card=ToolCard(name="run_python", input_params=schema), func=run_code)
await tool.invoke({"code": "print(1)"})   # -> {"code": "print(1)"}
```

**与旧版的区别**：`openjiuwen_py.runner.LegacyTool(card, func)` 仍是单参 handler（`func(inputs)`）；需要 `**inputs` 语义请用 `LocalFunction`。
