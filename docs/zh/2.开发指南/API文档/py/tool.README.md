# tool

[返回 Python 绑定总览](../py.README.md)

源码：`crates/ffi/py/python/openjiuwen_py/tool/`（`base.py`、`types.py`、`__init__.py`），Rust 桥 `crates/ffi/py/src/tool_bridge.rs`。

**类型**：

| 接口 | 说明 |
| --- | --- |
| [Tool](tool/tool.md) | 工具抽象基类（子类化入口） |
| [ToolCard](tool/tool_card.md) | 工具卡片 |
| [LocalFunction](tool/local_function.md) | 把可调用对象包装成工具 |
| [ToolOutput](tool/tool_output.md) | 工具执行结果 |

**注册到 core**：`ResourceMgr.add_tool(tool)` 接受 Python `Tool` 子类 / `LocalFunction`；注册时构造 `PyToolBridge`，读取 `card` 属性与 `invoke` / `stream` 绑定方法，并**快照 card**（注册后修改 card 需重新注册）。

**旧版兼容**：`openjiuwen_py.runner` 保留 `LegacyTool` / `LegacyToolCard` / `LegacyLocalFunction`（`_rust` 内同名类不变），其中 `LegacyTool(card, func)` 仍是单参 handler 约定。
