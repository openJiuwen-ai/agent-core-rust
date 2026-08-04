# Jiuwen Agents (demo_py)

三个 Python agent 跑在 [openjiuwen](https://pypi.org/project/openjiuwen/) core 之上的演示工程：

| agent | 端口 | 角色 |
|-------|------|------|
| `jiuwen_nav` | 8001 | 地图 / 导航 / POI / 天气（高德） |
| `jiuwen_pc`  | 8002 | PC 控制：bash / 文件 / GUI 自动化 / 截屏 OCR / 系统监控 |
| `jiuwen_sa`  | 8768 | 通用 SA agent，可调 nav/pc、接 MCP、跑 skills |

外加 FastAPI 后端（18765，WS↔SSE 桥）和 Vite 前端（8765）。

`jiuwen_sa` 的内核可切换：`python`（纯 Python `openjiuwen`）或 `rust`（`openjiuwenrust` PyO3 扩展，默认）。

---

## 快速开始

```bash
cd ~/code/agent-core-rust/demo_py
./start.sh        # 启动全部服务（首次运行会自动建配置，见下）
```

首次启动会：

1. 自动创建工作目录 `~/.jiuwen_agents/` 及子目录（见下）。
2. 若 `~/.jiuwen_agents/config.yaml` 不存在，写入一份**脱敏样例**并打印醒目提示，列出需要你填的 key。

```bash
./stop.sh        # 停止全部服务
```

打开浏览器：<http://localhost:8765>

---

## 工作目录

所有运行时产物统一放在 `~/.jiuwen_agents/`（旧名 `~/.hupii_agent`，已迁移）：

```
~/.jiuwen_agents/
├── config.yaml              # 配置文件（首次自动生成样例）
├── logs/                    # 全部日志
│   ├── jiuwen_agents.log    #   start/stop 脚本主日志
│   ├── nav.log  pc.log  sa.log  backend.log  frontend.log
│   ├── runner.log  llm.log  session.log        # openjiuwen SDK trace（file handler）
│   ├── run/  interface/  performance/           # SDK 内置分类 trace 子目录
├── sessions/                # 会话快照（session_store 模式）
├── skills/                  # jiuwen_sa 的 markdown skills
├── workspace/               # MCP filesystem server 的根目录
├── pids/                    # start.sh 写的 PID 文件
├── checkpointer.db          # SQLite 检查点（persistence 模式）
├── mcp.db                   # MCP sqlite server 的库
└── cron.db                  # MCP cron server 的库
```

> 注：openjiuwen SDK 的 file-handler 日志路径由 `src/config.py` 在 import 时钉死到 `~/.jiuwen_agents/logs/`，因此 `demo_py/` 下**不会**再长出 `logs/` 目录。若你在 `demo_py/` 下看到 `logs/`，说明某个入口文件把 `import openjiuwen` 写在了 `import src.config` 之前——保持 `src.config` 在前即可。

环境变量 `JIUWEN_*`（旧名 `HUPII_*` 仍兼容）可覆盖配置文件里的值，见下文。

---

## 配置文件

`~/.jiuwen_agents/config.yaml` 是单一配置来源。`start.sh` 首次运行生成的样例已带完整结构，你只需填 key。

### 必填项（首次启动会提醒）

```yaml
base_url: https://api.deepseek.com
api_key: YOUR_DEEPSEEK_API_KEY        # ← platform.deepseek.com
model: deepseek-chat

amap:
  api_key: YOUR_AMAP_API_KEY           # ← lbs.amap.com（jiuwen_nav 用）
  tool_mode: mcp_sse                   # "mcp_sse"（官方 SSE）或 "local"（直连 REST）
  mcp_sse_url: ''                      # 留空用默认高德 SSE 端点

mcp:
  servers:
    tavily: &tavily
      command: npx
      args: ["-y", "tavily-mcp@latest"]
      env:
        TAVILY_API_KEY: "YOUR_TAVILY_API_KEY"   # ← tavily.com（联网搜索）
```

### 切换 LLM provider

默认用 deepseek（OpenAI 兼容）。切到 Anthropic：

```yaml
base_url: https://api.anthropic.com
api_key: sk-ant-...
model: claude-sonnet-4-20250514
```

### 切换 jiuwen_sa 内核

```yaml
agent_core_backend: rust     # 默认。openjiuwenrust PyO3 扩展
# agent_core_backend: python  # 纯 Python openjiuwen core（无需编译 rust）
```

- **rust**（默认，推荐）：需要先在 `agent-core-rust` 仓库编译并安装扩展：

  ```bash
  cd ~/code/agent-core-rust && ./build.sh        # maturin develop --release 装进当前 env
  ```

  改了 `.rs` 源码后重跑 `build.sh` 生效（Python 侧的 `.py` 是 editable 即时生效，但 `_rust*.so` 是编译产物，不会自动更新）。
- **python**：纯 Python 后端，`pip install openjiuwen` 即可，无需 rust。

环境变量覆盖：`JIUWEN_AGENT_CORE_BACKEND`（或 `HUPII_AGENT_CORE_BACKEND`）。

### MCP 服务器

`mcp.servers` 下是规范定义（YAML 锚点 `&name`），`mcp.sa/pc/nav.servers` 下用 `*name` 引用进各 agent 的工具集。`<HOME>` 在加载时展开为用户家目录。

stdio server 需要本地装好对应工具，首次启动才快：

```bash
# Python 官方 MCP servers（git/fetch/sqlite/time）
uv tool install mcp-server-git mcp-server-fetch mcp-server-sqlite mcp-server-time
# npx 系（filesystem/pdf/markdown/excel/system/cron/tavily）首次调用时自动安装，较慢
```

`streamable_http` 类型（`mcp_fetch`/`mcp_12306`/`mcp_stock`/`mcp_flight`）是公开远程 MCP，无需 key。

### 会话恢复

```yaml
session:
  checkpointer_db_path: <HOME>/.jiuwen_agents/checkpointer.db
  context_restore_mode: none          # "none" | "persistence" | "session_store"
```

- `none`：不跨重启恢复。
- `persistence`：SQLite 检查点，按 session_id 恢复。
- `session_store`：后端 SessionStore（`~/.jiuwen_agents/sessions/`）注入历史。

---

## 环境变量

所有配置项都可用环境变量覆盖（优先于 `config.yaml`）。命名 `JIUWEN_<大写项>`，旧前缀 `HUPII_` 仍兼容：

| 变量 | 覆盖项 |
|------|--------|
| `JIUWEN_API_KEY` | `api_key` |
| `JIUWEN_BASE_URL` | `base_url` |
| `JIUWEN_MODEL` | `model` |
| `JIUWEN_LOG_LEVEL` | `log_level`（`DEBUG`/`INFO`/`WARNING`） |
| `JIUWEN_AGENT_CORE_BACKEND` | `agent_core_backend` |
| `JIUWEN_AMAP_API_KEY` | `amap.api_key` |
| `JIUWEN_NAV_PORT` / `JIUWEN_PC_PORT` / `JIUWEN_SA_PORT` | a2a/sa 端口 |
| `JIUWEN_PORT` | 后端端口（默认 18765） |

---

## 日志

全在 `~/.jiuwen_agents/logs/`：

- **服务日志**（start.sh stdout/stderr 重定向）：`nav.log` / `pc.log` / `sa.log` / `backend.log` / `frontend.log` / `jiuwen_agents.log`。
- **SDK trace**（file handler）：`runner.log` / `llm.log` / `session.log` / `run/jiuwen.log` / `interface/` / `performance/`。
- rust 内核的 `tracing` 日志走 stdout，已重定向进对应服务日志（`sa.log` 等）。

调 `log_level: DEBUG` 可拿到 step-level 全量 trace。

---

## Skills

`jiuwen_sa` 支持加载 markdown skill，放在 `~/.jiuwen_agents/skills/<skill_name>/SKILL.md`（及附带的脚本/资源）。`src/jiuwen_sa/tools/skill_tools.py` 的 `discover_skills()` 会扫描该目录并注册为工具。skill 名以 `_` / `.` 开头的会被忽略。

---

## 服务管理

```bash
./start.sh        # 启动；首次自动建工作目录 + 样例 config
./stop.sh         # 按名停止 jiuwen_nav / jiuwen_pc / jiuwen_sa / backend / frontend
```

`stop.sh` 的日志会逐个打印每个服务的停止/清理状态；端口仍占用时强制 `kill -9` 并按服务名报告。

单独跑某个 agent（调试用）：

```bash
python -m src.jiuwen_nav.a2a_server    # 仅 nav，端口 8001
python -m src.jiuwen_pc.a2a_server     # 仅 pc，端口 8002
python -m src.jiuwen_sa.server         # 仅 sa，端口 8768
python -m src.web.app                  # 仅后端，端口 18765
```

前端单独跑（开发模式）：

```bash
cd src/web/webui && npm install && npm run dev    # http://localhost:8765
```

---

## 依赖

`pyproject.toml` 是依赖唯一来源。`start.sh` 首次会 `pip install .`。

```bash
pip install .            # 基础依赖（nav/pc/sa + web）
pip install .[ocr]        # 额外：PaddleOCR（jiuwen_pc 的 screen_ocr 工具，重，按需）
```

> `openjiuwenrust`（rust 内核）**不在 PyPI**，由 `agent-core-rust` 仓库 editable 安装（`build.sh`），不能由 `pip install .` 自动装。用 rust 内核前先跑一次 `~/code/agent-core-rust/build.sh`。
