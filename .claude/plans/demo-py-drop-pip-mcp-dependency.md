# 方案：demo_py 卸载 pip `mcp` 库，rust core 完全用 rust MCP 能力

## 目标
`pip uninstall mcp` 后，demo_py 在 **rust core** 下完全正常运行（A2A nav/pc/sa + webui）。
python `mcp` SDK 仅作为 **python backend** 的可选依赖（需要时再 `pip install mcp`）。

---

## 1. 现状：哪些文件依赖 pip `mcp` 库

pip 包名：**`mcp`**（v1.27.2，`pip show mcp`）。
依赖它的文件分两类：

### A. 顶层 import（卸载后 `import` 该模块就 ImportError —— 必须处理）

| 文件 | 问题 import（模块顶层，无缩进） |
|------|-------------------------------|
| `src/jiuwen_nav/tools/amap_mcp_tool.py` | L18 `from mcp import ClientSession`<br>L19 `from mcp.client.sse import sse_client` |
| `src/jiuwen_nav/tools/ephemeral_http_mcp_tool.py` | L25 `from mcp import ClientSession`<br>L26 `from mcp.client.streamable_http import streamablehttp_client` |
| `src/jiuwen_pc/tools/ephemeral_http_mcp_tool.py` | 同上（L25/26） |
| `src/jiuwen_sa/tools/ephemeral_http_mcp_tool.py` | 同上（L25/26） |

### B. 函数内 import（卸载后模块能 import，只有调用时才报错 —— 安全，无需改）

| 文件 | 问题 import（在函数体/try 块内） |
|------|-------------------------------|
| `src/jiuwen_nav/tools/ephemeral_stdio_mcp_tool.py` | L37-38（函数内） |
| `src/jiuwen_pc/tools/ephemeral_stdio_mcp_tool.py` | L37-38（函数内） |
| `src/jiuwen_sa/tools/ephemeral_stdio_mcp_tool.py` | L40-41（函数内） |

### C. 级联触发（不是直接 import mcp，但顶层 import 了 A 类模块，导致模块加载时就炸）

这是真正的障碍 —— 即使 rust 路径不调 python mcp 函数，**模块加载链**会强制 import mcp：

| 入口模块 | 顶层 import 链 | 触发的 A 类模块 |
|---------|---------------|----------------|
| `jiuwen_nav.tools.__init__` | `from .amap_mcp_tool import create_amap_mcp_tools`（L17） | amap_mcp_tool（**顶层 mcp**） |
| `jiuwen_nav.tools.mcp_tools` | `from .ephemeral_http_mcp_tool import (...)`（L37） + `from .ephemeral_stdio_mcp_tool import (...)`（L32） | ephemeral_http_mcp_tool（**顶层 mcp**） |
| `jiuwen_sa.tools.__init__` | `from .mcp_tools import create_mcp_tools`（L12） → 级联 ephemeral_http/stdio | 同上 |
| `jiuwen_sa.tools.mcp_tools` | 顶层 import ephemeral_http/stdio | 同上 |
| `jiuwen_pc.tools.__init__` | `from .mcp_tools import create_mcp_tools`（L12） → 级联 | 同上 |
| `jiuwen_pc.tools.mcp_tools` | 顶层 import ephemeral_http/stdio | 同上 |

**结论**：只要 `tools/__init__.py` 或 `mcp_tools.py` 被加载（agent 启动必然加载），顶层 mcp import 就会触发 → 卸载 mcp 后直接 ImportError，rust 路径也挂。

## 2. 死代码发现

`create_amap_mcp_tools`（`amap_mcp_tool.py`）**没有任何调用方**：
- grep 全代码库，只命中 `tools/__init__.py` 的 re-export 和文件自身的定义。
- nav 的 `mcp_sse` 模式现在走 `agent.initialize()` 里 `create_rust_mcp_tools`（rust）/ `add_mcp_server`（python），**不调 `create_amap_mcp_tools`**。
- `amap_mcp_tool.py` 整个文件是历史遗留（SSE 直连时代的产物），可删。

## 3. 方案

核心原则：**把 mcp SDK 变成延迟 import（函数内），rust backend 下永不触发**。
这样卸载 mcp 后 rust 路径无感；只有显式调 python mcp 路径（python backend）才会加载 mcp，而那时会装。

### 改动 1：删除死代码 `amap_mcp_tool.py`
- 删 `src/jiuwen_nav/tools/amap_mcp_tool.py`（无调用方）。
- 删 `src/jiuwen_nav/tools/__init__.py` 里 L17 `from .amap_mcp_tool import create_amap_mcp_tools` + L52 `__all__` 里的 `"create_amap_mcp_tools"` + L7 文档行。
- 这一步直接消掉 nav `tools/__init__` → amap_mcp_tool 的顶层 mcp 级联。

### 改动 2：`mcp_tools.py` 的 ephemeral import 改延迟（nav/pc/sa 三处）
把 `from .ephemeral_stdio_mcp_tool import (...)` 和 `from .ephemeral_http_mcp_tool import (...)` 从模块顶层**移进 `_create_python_sdk_mcp_tools` 函数体内**（rust 路径 `_create_rust_mcp_tools` 不触发）。

示例（nav，pc/sa 同形）：
```python
# 删掉顶层:
# from src.jiuwen_nav.tools.ephemeral_stdio_mcp_tool import (...)
# from src.jiuwen_nav.tools.ephemeral_http_mcp_tool import (...)
from src.jiuwen_nav.tools.ephemeral_http_mcp_tool import create_streamable_http_mcp_tools  # 也移进去

async def _create_python_sdk_mcp_tools(mcp_servers):
    from src.jiuwen_nav.tools.ephemeral_stdio_mcp_tool import (
        EphemeralStdioMcpTool, list_stdio_mcp_tool_defs, stdio_params_from_mcp_config,
    )
    from src.jiuwen_nav.tools.ephemeral_http_mcp_tool import create_streamable_http_mcp_tools
    ...
```
- 效果：import `mcp_tools` 不再级联 import `ephemeral_http_mcp_tool` → 不再顶层 import mcp。
- `ephemeral_stdio_mcp_tool` 本来就是函数内 import mcp，但把它从 `mcp_tools` 顶层移进函数后，连模块加载都不碰它了。

### 改动 3：`ephemeral_http_mcp_tool.py` 的顶层 mcp import 改延迟（nav/pc/sa 三处）
即使改动 2 让 `mcp_tools` 不再顶层拉它，`ephemeral_http_mcp_tool` 自身的顶层 `from mcp import ClientSession` 仍是个雷（任何地方 `import ephemeral_http_mcp_tool` 都炸）。把它改成函数内 import：
```python
# 删掉顶层:
# from mcp import ClientSession
# from mcp.client.streamable_http import streamablehttp_client

# 在 list_tools / invoke 等用到的方法里:
def _connect(self):
    from mcp import ClientSession
    from mcp.client.streamable_http import streamablehttp_client
    ...
```
（`ClientSession` / `streamablehttp_client` 只在 connect/list/invoke 时用，移进去安全。）

### 改动 4（可选，更干净）：rust-only 模式下直接不导出 python mcp 路径
在 `tools/__init__.py` / `mcp_tools.py` 顶部按 `AGENT_CORE_BACKEND` 分流，rust 下连 `ephemeral_*` 模块都不提及。但改动 1+2+3 已经让 rust 路径在卸载 mcp 后能跑，改动 4 是锦上添花、增加分支复杂度，**建议不做**，保持单一 mcp_tools 入口 + 延迟 import 即可。

## 4. 改动清单

| 文件 | 改动 | 类型 |
|------|------|------|
| `src/jiuwen_nav/tools/amap_mcp_tool.py` | 删除整个文件 | 死代码 |
| `src/jiuwen_nav/tools/__init__.py` | 删 amap_mcp_tool 的 re-export + __all__ + 文档行 | 级联断开 |
| `src/jiuwen_nav/tools/mcp_tools.py` | ephemeral import 移进 `_create_python_sdk_mcp_tools` 函数体 | 延迟 import |
| `src/jiuwen_nav/tools/ephemeral_http_mcp_tool.py` | 顶层 `from mcp import` → 函数内 | 延迟 import |
| `src/jiuwen_pc/tools/mcp_tools.py` | 同 nav | 延迟 import |
| `src/jiuwen_pc/tools/ephemeral_http_mcp_tool.py` | 同 nav | 延迟 import |
| `src/jiuwen_sa/tools/mcp_tools.py` | 同 nav | 延迟 import |
| `src/jiuwen_sa/tools/ephemeral_http_mcp_tool.py` | 同 nav | 延迟 import |

`ephemeral_stdio_mcp_tool.py`（三个 agent 各一份）**不用改** —— 它的 mcp import 已经在函数内了。

## 5. 验证步骤

1. 应用改动 1-3。
2. **不装 mcp**：`pip uninstall mcp`（或先 `pip show mcp` 记下版本，验证完能装回）。
3. **import 自检**（rust backend）：
   ```bash
   cd demo_py
   python -c "
   import src.config
   from src.config import get_config
   print('backend=', get_config().agent_core_backend)  # 应为 rust
   import importlib
   for m in ['src.jiuwen_nav.tools','src.jiuwen_nav.tools.mcp_tools','src.jiuwen_pc.tools','src.jiuwen_pc.tools.mcp_tools','src.jiuwen_sa.tools','src.jiuwen_sa.tools.mcp_tools']:
       importlib.import_module(m); print('ok', m)
   "
   ```
   应全部 ok，无 ImportError。
4. **功能自检**：`./stop.sh && ./start.sh` → 5 服务存活；nav 发 SendMessage "导航从西安去北京" → 非空结果（amap 经 rust PyMcpClient）。
5. **回归 python backend（可选，需装回 mcp）**：`pip install mcp`，config 改 `agent_core_backend: python`，确认 nav mcp_sse 模式 python 路径仍工作（`_create_python_sdk_mcp_tools` 延迟 import mcp 能正常加载）。
6. 若不回归 python backend，**建议保留 `mcp` 在 requirements 注释里**（说明 python backend 需要它），但默认不装。

## 6. 风险

- **python backend 断链**：卸载 mcp 后切 python backend 会挂（`_create_python_sdk_mcp_tools` 第一次 import mcp 就 ImportError）。**这是预期行为** —— python backend 需要装 mcp。文档里说明即可。
- **`amap_mcp_tool.py` 删除**：确认无调用方（已验证 grep 为空）。但它是 `sse_client` 直连 amap 的老实现，若有外部脚本 import 它需注意（demo_py 内无）。
- **`httpx-sse` / `sse-starlette` 等传递依赖**：`pip uninstall mcp` 不会自动卸这些，可能残留但无害。
