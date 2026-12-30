# tool

[Back to the Python binding overview](../py.README.md)

Source: `crates/ffi/py/python/openjiuwen_py/tool/` (`base.py`, `types.py`, `__init__.py`), Rust bridge `crates/ffi/py/src/tool_bridge.rs`.

**Types**:

| API | Purpose |
| --- | --- |
| [Tool](tool/tool.md) | Tool abstract base class (subclassing entry point) |
| [ToolCard](tool/tool_card.md) | Tool metadata |
| [LocalFunction](tool/local_function.md) | Wrap a callable as a tool |
| [ToolOutput](tool/tool_output.md) | Tool execution result |

**Registering into core**: `ResourceMgr.add_tool(tool)` accepts Python `Tool` subclasses and `LocalFunction`. Registration builds a `PyToolBridge` that reads the `card` attribute plus the bound `invoke` / `stream` methods and **snapshots the card** (re-register after mutating the card).

**Legacy compatibility**: `openjiuwen_py.runner` keeps `LegacyTool` / `LegacyToolCard` / `LegacyLocalFunction` (unchanged inside `_rust`); `LegacyTool(card, func)` still uses the single-argument handler convention.
