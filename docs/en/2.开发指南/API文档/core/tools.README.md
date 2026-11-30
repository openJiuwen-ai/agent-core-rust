# tools

Facade: `crates/core/src/tools.rs`. The former `foundation::tool` surface was merged here. Public APIs are split into the Tool core, local functions, and MCP.

**Features**: Core types are always present; local functions and MCP follow feature gates

**Types / traits / submodules**:

| API | Description |
| --- | --- |
| [Tool / ToolCard / ToolExecutionContext](tools/tool.md) | Core interfaces, usage contracts, and examples |
| [function](tools/function.README.md) | Local function tools |
| [mcp](tools/mcp.README.md) | MCP clients, tools, and tasks |

[Back to core overview](../core.README.md)
