"""
Model configuration for Jiuwen Agents.
Supports Anthropic API protocol.
"""

import os
from pathlib import Path
from typing import Optional
import yaml
from dotenv import load_dotenv


# Default config path. Working dir is ~/.jiuwen_agents/ (config/skills/sessions/
# dbs/logs all live here). Migrated from ~/.hupii_agent.
WORK_DIR = Path.home() / ".jiuwen_agents"
CONFIG_PATH = WORK_DIR / "config.yaml"

# Subdirectories the agents expect to exist (logs/pids are also created by
# start.sh, but creating them here keeps `python -m src.jiuwen_sa.server` and
# other direct entry points working without start.sh).
WORK_SUBDIRS = ("workspace", "sessions", "skills", "logs", "pids")

# A sanitized, self-documenting config.yaml template written on first run
# (when ~/.jiuwen_agents/config.yaml does not exist yet). Keys the user must
# fill in are marked with a "YOUR_..._KEY" placeholder and a comment pointing
# at where to get one. The mcp.* block is kept verbatim from the reference
# config so the user can just uncomment/edit the servers they want — the
# streamable_http URLs below are public (no auth), the stdio servers need the
# matching tool installed (see inline comments).
EXAMPLE_CONFIG_YAML = """\
# ──────────────────────────────────────────────────────────────────────────
# Jiuwen Agents — example config.yaml (auto-generated on first run).
# Edit this file (it lives at ~/.jiuwen_agents/config.yaml) and fill in the
# placeholders marked YOUR_..., then restart the services.
#
# Env vars override values here: set JIUWEN_API_KEY / JIUWEN_AMAP_API_KEY /
# JIUWEN_MODEL / ... (legacy HUPII_* names also accepted as fallback).
# ──────────────────────────────────────────────────────────────────────────

# LLM provider. Default uses deepseek (OpenAI-compatible base_url + key).
# Switch to Anthropic by setting base_url to https://api.anthropic.com and
# api_key to your Anthropic key; model to a claude-* name.
base_url: https://api.deepseek.com
api_key: YOUR_DEEPSEEK_API_KEY        # ← get one at https://platform.deepseek.com
model: deepseek-chat                  # e.g. deepseek-chat / deepseek-reasoner
system_prompt: You are a helpful AI assistant.
max_iterations: 50

# Logging level: DEBUG (dev, step-level traces) | INFO/WARNING (prod).
log_level: INFO

# jiuwen_sa kernel: "rust" (openjiuwenrust PyO33 — the rust core, default) |
# "python" (openjiuwen pure-Python core). The rust core needs the
# agent-core-rust repo built & `maturin develop`-installed; if you haven't
# built it yet, run ~/code/agent-core-rust/build.sh, or fall back to "python".
agent_core_backend: rust

# A2A remote agent endpoints (local ports the services listen on).
a2a:
  nav_port: 8001
  nav_url: http://127.0.0.1:8001/a2a/jsonrpc/
  pc_port: 8002
  pc_url: http://127.0.0.1:8002/a2a/jsonrpc/
  sa_port: 8768
  sa_url: http://127.0.0.1:8768

# Amap (高德) — used by jiuwen_nav for geocoding/routing/weather.
# tool_mode: "mcp_sse" (official amap MCP server) | "local" (direct REST).
#   "mcp_sse" = use the official amap MCP server over streamable_http
#   (the /sse endpoint is being phased out; /mcp is the current one).
amap:
  api_key: YOUR_AMAP_API_KEY          # ← get one at https://lbs.amap.com
  tool_mode: mcp_sse
  mcp_url: ''                         # leave '' to use the default amap streamable_http endpoint (https://mcp.amap.com/mcp?key=<api_key>)
  mcp_sse_url: ''                     # legacy alias (kept for backward-compat; prefer mcp_url)

session:
  # SQLite checkpointer path (only used when context_restore_mode = persistence)
  checkpointer_db_path: <HOME>/.jiuwen_agents/checkpointer.db
  # Context restore after restart: "none" | "persistence" | "session_store"
  context_restore_mode: none

# ── MCP servers ────────────────────────────────────────────────────────────
# Definitions under mcp.servers are referenced into per-agent categories by
# YAML anchor (*name). Each agent only loads the servers listed under its own
# category. "<HOME>" in args/cwd is expanded to the user home dir at load.
#
# stdio servers need their tool installed so startup is instant — the Python
# ones via:  uv tool install mcp-server-git mcp-server-fetch \\
#                      mcp-server-sqlite mcp-server-time
# the npx ones auto-install on first use (slower first call).
mcp:
  servers:
    filesystem: &filesystem
      command: npx
      args: ["-y", "@modelcontextprotocol/server-filesystem", "<HOME>/.jiuwen_agents/workspace"]
    git: &git
      command: mcp-server-git
      args: ["--repository", "<HOME>/code/agent-core-rust"]
    fetch: &fetch
      command: mcp-server-fetch
      args: []
    sqlite: &sqlite
      command: mcp-server-sqlite
      args: ["--db-path", "<HOME>/.jiuwen_agents/mcp.db"]
    time: &time
      command: mcp-server-time
      args: []
    tavily: &tavily
      command: npx
      args: ["-y", "tavily-mcp@latest"]
      env:
        TAVILY_API_KEY: "YOUR_TAVILY_API_KEY"   # ← get one at https://tavily.com
    pdf: &pdf
      command: npx
      args: ["-y", "@modelcontextprotocol/server-pdf", "--stdio"]
    markdown: &markdown
      command: npx
      args: ["-y", "mcp-server-markdown", "<HOME>/.jiuwen_agents/workspace"]
    excel: &excel
      command: npx
      args: ["-y", "excel-mcp@1.0.5"]
    system: &system
      command: npx
      args: ["-y", "mcp-server-monitor"]
    cron: &cron
      command: npx
      args: ["-y", "mcp-cron", "-transport", "stdio", "-db-path", "<HOME>/.jiuwen_agents/cron.db"]
    # --- public streamable_http MCP servers (no auth needed) ---
    mcp_fetch: &mcp_fetch
      transport: streamable_http
      url: "https://mcp.api-inference.modelscope.net/ab95c3c9f54145/mcp"
    mcp_12306: &mcp_12306
      transport: streamable_http
      url: "https://mcp.api-inference.modelscope.net/44783b2689d748/mcp"
    mcp_stock: &mcp_stock
      transport: streamable_http
      url: "https://mcp.api-inference.modelscope.net/9890a024054942/mcp"
    mcp_flight: &mcp_flight
      transport: streamable_http
      url: "https://mcp.api-inference.modelscope.net/7f55641947fd40/mcp"

  # Per-category lists — drop *name references in/out to tune each agent's tools.
  sa:
    servers:
      filesystem: *filesystem
      git: *git
      fetch: *fetch
      sqlite: *sqlite
      time: *time
      tavily: *tavily
      pdf: *pdf
      markdown: *markdown
      excel: *excel
      cron: *cron
      mcp_fetch: *mcp_fetch
      mcp_12306: *mcp_12306
      mcp_stock: *mcp_stock
      mcp_flight: *mcp_flight
  pc:
    servers:
      system: *system
  nav:
    servers: {}
"""


def ensure_workdir_initialized() -> bool:
    """Create ~/.jiuwen_agents/ and its subdirs, and if config.yaml does not
    exist yet, write a sanitized example config there for the user to edit.

    Returns True if a fresh config.yaml was just written (i.e. this is a
    first run and the user should be told to go fill in their API keys /
    MCP servers), False if the workdir already had a config.

    Safe to call repeatedly (idempotent). Called once at first import of
    src.config (every agent imports it early), so all entry points —
    start.sh, `python -m src.jiuwen_sa.server`, the a2a servers — benefit.
    """
    try:
        WORK_DIR.mkdir(parents=True, exist_ok=True)
        for sub in WORK_SUBDIRS:
            (WORK_DIR / sub).mkdir(parents=True, exist_ok=True)
    except OSError:
        # If we can't even make the workdir, ModelConfig() will surface the
        # real error when it tries to read the config; don't crash on import.
        return False

    if CONFIG_PATH.exists():
        return False

    try:
        CONFIG_PATH.write_text(EXAMPLE_CONFIG_YAML, encoding="utf-8")
        return True
    except OSError:
        return False


def _configure_openjiuwen_logs() -> None:
    """Pin the openjiuwen SDK's file-handler ``log_path`` to the shared
    working dir so the runner/session/llm/common/interface/performance
    trace files land under ``~/.jiuwen_agents/logs/`` instead of
    ``<cwd>/logs/`` (which produced stray ``demo_py/logs/logs/`` trees).

    The SDK default ``log_path`` is the *relative* ``./logs/``; it resolves
    against the process cwd, so where the files end up depends on where the
    agent was launched from. We override it once, at first import of this
    module (every agent imports ``src.config`` early), to an absolute path.
    Only the Python-side file handlers are affected; the rust core's
    ``tracing`` logs go to stdout/stderr and are already captured in the
    per-service ``*.log`` files by start.sh's redirection.
    """
    log_path = str(WORK_DIR / "logs") + "/"
    backend = (_env("AGENT_CORE_BACKEND") or "python").strip().lower()
    if backend == "rust":
        # Rust core logs via `tracing` to stdout/stderr, captured into the
        # per-service *.log files by start.sh's redirection. The python-only
        # configure_log_config below has no rust-side effect (and openjiuwen
        # may be uninstalled under the rust backend), so skip it entirely.
        return
    try:
        from openjiuwen.core.common.logging.log_config import configure_log_config

        configure_log_config(
            {
                "backend": "default",
                "level": _env("LOG_LEVEL") or "INFO",
                "log_path": log_path,
                "output": ["console", "file"],
            }
        )
    except Exception:
        # If the SDK isn't importable or rejects the config, fall back to the
        # SDK default (./logs/) rather than crashing the agent on import.
        pass


def _env(name: str, default: Optional[str] = None) -> Optional[str]:
    """Read an env var, preferring ``JIUWEN_<name>`` over ``HUPII_<name>``.

    The project was renamed from hupii_agent to jiuwen_agents. New env vars
    use the ``JIUWEN_`` prefix; the legacy ``HUPII_`` prefix is kept as a
    fallback so existing shells/docs that export ``HUPII_*`` keep working.
    Pass the bare suffix (e.g. ``"API_KEY"``) — this checks both prefixes.
    """
    return os.getenv(f"JIUWEN_{name}") or os.getenv(f"HUPII_{name}", default)


def load_config_file() -> dict:
    """Load configuration from ~/.jiuwen_agents/config.yaml."""
    if CONFIG_PATH.exists():
        with open(CONFIG_PATH, encoding="utf-8") as f:
            return yaml.safe_load(f) or {}
    return {}


class ModelConfig:
    """Configuration for AI model connection using Anthropic protocol."""

    def __init__(
        self,
        base_url: Optional[str] = None,
        api_key: Optional[str] = None,
        model: Optional[str] = None,
        system_prompt: Optional[str] = None,
        max_iterations: Optional[int] = None,
        nav_url: Optional[str] = None,
        pc_url: Optional[str] = None,
        nav_port: Optional[int] = None,
        pc_port: Optional[int] = None,
        sa_url: Optional[str] = None,
        sa_port: Optional[int] = None,
        amap_api_key: Optional[str] = None,
        amap_tool_mode: Optional[str] = None,
        amap_mcp_sse_url: Optional[str] = None,
        context_restore_mode: Optional[str] = None,
        checkpointer_db_path: Optional[str] = None,
        mcp_servers: Optional[dict] = None,
        agent_core_backend: Optional[str] = None,
    ):
        # Load .env file
        load_dotenv()

        # Load config file as primary source
        config_data = load_config_file()

        # Initialize with provided values first, then config file, then env fallbacks
        self.base_url = (
            base_url
            or config_data.get("base_url")
            or _env("BASE_URL")
            or "https://api.anthropic.com"
        )

        self.api_key = (
            api_key
            or config_data.get("api_key")
            or _env("API_KEY")
            or os.getenv("ANTHROPIC_API_KEY")
            or ""
        )

        self.model = (
            model
            or config_data.get("model")
            or _env("MODEL")
            or "claude-sonnet-4-20250514"
        )

        self.system_prompt = (
            system_prompt
            or config_data.get("system_prompt")
            or "You are a helpful AI assistant."
        )

        self.max_iterations = (
            max_iterations
            or config_data.get("max_iterations")
            or int(_env("MAX_ITERATIONS", "10") or "10")
        )

        # Logging: dev=DEBUG (full step-level trace), prod=INFO/WARNING.
        # Toggled here so debug logs stay in code; never edited out.
        self.log_level = (
            _env("LOG_LEVEL")
            or config_data.get("log_level")
            or "INFO"
        )

        # A2A remote agent endpoints
        a2a_config = config_data.get("a2a", {})
        self.nav_url = (
            nav_url
            or a2a_config.get("nav_url")
            or _env("NAV_URL")
            or "http://127.0.0.1:8001/a2a/jsonrpc/"
        )
        self.pc_url = (
            pc_url
            or a2a_config.get("pc_url")
            or a2a_config.get("ctrl_url")  # backward compat
            or _env("PC_URL")
            or _env("CTRL_URL")  # backward compat
            or "http://127.0.0.1:8002/a2a/jsonrpc/"
        )
        self.nav_port = (
            nav_port
            or a2a_config.get("nav_port")
            or int(_env("NAV_PORT", "8001") or "8001")
        )
        self.pc_port = (
            pc_port
            or a2a_config.get("pc_port")
            or a2a_config.get("ctrl_port")  # backward compat
            or int(_env("PC_PORT", "") or "")  # backward compat
            or int(_env("CTRL_PORT", "8002") or "8002")  # backward compat
        )
        # jiuwen_sa standalone HTTP service (SSE /stream). The backend calls
        # {sa_url}/stream + {sa_url}/health.
        self.sa_url = (
            sa_url
            or a2a_config.get("sa_url")
            or _env("SA_URL")
            or "http://127.0.0.1:8768"
        )
        self.sa_port = (
            sa_port
            or a2a_config.get("sa_port")
            or int(_env("SA_PORT", "8768") or "8768")
        )

        # Amap (高德地图) API Key
        amap_config = config_data.get("amap", {})
        self.amap_api_key = (
            amap_api_key
            or amap_config.get("api_key")
            or _env("AMAP_KEY")
            or ""
        )

        # Amap tool mode: "local" (self-built tools) or "mcp_sse" (高德官方 MCP Server)
        self.amap_tool_mode = (
            amap_tool_mode
            or amap_config.get("tool_mode")
            or _env("AMAP_TOOL_MODE")
            or "local"
        )

        # Amap MCP URL — the official amap MCP server endpoint, reached over
        # streamable_http (amap's SSE endpoint at /sse is being phased out; the
        # /mcp streamable_http endpoint is the current one). Optional — if left
        # empty, auto-built from api_key as `https://mcp.amap.com/mcp?key=<key>`.
        # The legacy `mcp_sse_url` config key / AMAP_MCP_SSE_URL env var are read
        # as backward-compat aliases; `amap_mcp_sse_url` itself is kept for the
        # same reason (no broad rename). amap_tool_mode="mcp_sse" still means
        # "use the official amap MCP server" — only the wire transport changed.
        self.amap_mcp_sse_url = (
            amap_mcp_sse_url
            or amap_config.get("mcp_sse_url")
            or _env("AMAP_MCP_SSE_URL")
            or ""
        )
        self.amap_mcp_url = (
            amap_config.get("mcp_url")
            or _env("AMAP_MCP_URL")
            or self.amap_mcp_sse_url
            or (f"https://mcp.amap.com/mcp?key={self.amap_api_key}" if self.amap_api_key else "")
        )

        # Context restore mode: how to restore conversation history after service restart
        # "none" = no restore (default), "persistence" = SQLite checkpointer, "session_store" = inject from SessionStore
        session_config = config_data.get("session", {})
        self.context_restore_mode = (
            context_restore_mode
            or session_config.get("context_restore_mode")
            or _env("CONTEXT_RESTORE_MODE")
            or "none"
        )

        # SQLite checkpointer DB path (only used when context_restore_mode=persistence)
        self.checkpointer_db_path = (
            checkpointer_db_path
            or session_config.get("checkpointer_db_path")
            or _env("CHECKPOINTER_DB_PATH")
            or str(WORK_DIR / "checkpointer.db")
        )

        # Standard official MCP stdio servers, grouped by agent category in
        # config.yaml: mcp.{sa,pc,nav}.servers. Each agent only loads its own
        # category (no hardcoded excludes in agent code). Each entry:
        # {command, args, env?, cwd?}. "<HOME>" in args/cwd is expanded to the
        # user home dir at load time.
        #
        # Canonical server defs live under mcp.servers (often via YAML anchors
        # referenced into the per-category maps); that top-level map is NOT
        # loaded by any agent directly, only the per-category maps are.
        mcp_config = config_data.get("mcp", {}) or {}
        home_dir = str(Path.home())
        # mcp_servers ctor arg (if passed) is treated as the `sa` category —
        # backward compat for callers that built a flat server map in code.
        override_sa = mcp_servers  # may be None

        def _expand_servers(raw: dict) -> dict:
            # Two entry shapes:
            # - stdio: {command, args?, env?, cwd?}  (command required)
            # - streamable_http: {transport: streamable_http, url}  (no command)
            # An entry with transport/url is passed through as-is (url is
            # absolute, no <HOME> expansion needed). A stdio entry missing
            # command is skipped (malformed).
            out = {}
            if not isinstance(raw, dict):
                return out
            for srv_name, srv_cfg in raw.items():
                if not isinstance(srv_cfg, dict):
                    continue
                transport = srv_cfg.get("transport")
                url = srv_cfg.get("url")
                if transport or url:
                    # HTTP-transport entry — pass url + transport through.
                    if not url:
                        continue
                    if not transport:
                        transport = "streamable_http"
                    out[srv_name] = {"transport": transport, "url": url}
                    continue
                command = srv_cfg.get("command")
                if not command:
                    continue
                expanded = {
                    "command": command,
                    "args": [
                        str(a).replace("<HOME>", home_dir) for a in (srv_cfg.get("args") or [])
                    ],
                }
                if isinstance(srv_cfg.get("env"), dict):
                    expanded["env"] = {
                        str(k): str(v).replace("<HOME>", home_dir)
                        for k, v in srv_cfg["env"].items()
                    }
                if srv_cfg.get("cwd"):
                    expanded["cwd"] = str(srv_cfg["cwd"]).replace("<HOME>", home_dir)
                out[srv_name] = expanded
            return out

        self.mcp_servers_by_category = {
            "sa": _expand_servers(override_sa if override_sa is not None
                                  else (mcp_config.get("sa") or {}).get("servers") or {}),
            "pc": _expand_servers((mcp_config.get("pc") or {}).get("servers") or {}),
            "nav": _expand_servers((mcp_config.get("nav") or {}).get("servers") or {}),
        }

        # ── Agent core backend switch ──
        # Which kernel jiuwen_sa uses: "python" (openjiuwen) or "rust"
        # (openjiuwenrust). Env var takes precedence; then config.yaml; else
        # "python" (zero-regression default). jiuwen_sa._core reads this to pick
        # the import namespace. Invalid values warn and fall back to "python".
        # Env: JIUWEN_AGENT_CORE_BACKEND preferred, HUPII_AGENT_CORE_BACKEND
        # kept as backward-compat fallback.
        backend_raw = (
            agent_core_backend
            or _env("AGENT_CORE_BACKEND")
            or config_data.get("agent_core_backend")
            or "python"
        ).strip().lower()
        if backend_raw not in ("python", "rust"):
            print(
                f"[config] agent_core_backend='{backend_raw}' invalid "
                f"(must be 'python' or 'rust'); falling back to 'python'"
            )
            backend_raw = "python"
        self.agent_core_backend = backend_raw

    def mcp_servers(self, category: str = "sa") -> dict:
        """Return the stdio MCP server map for an agent category
        (``sa`` / ``pc`` / ``nav``). Empty dict if the category is unknown
        or has no servers configured."""
        return self.mcp_servers_by_category.get(category, {}) or {}

    def to_dict(self) -> dict:
        """Export config as dictionary (without api_key for safety)."""
        return {
            "base_url": self.base_url,
            "model": self.model,
            "system_prompt": self.system_prompt,
            "max_iterations": self.max_iterations,
            "nav_url": self.nav_url,
            "pc_url": self.pc_url,
            "nav_port": self.nav_port,
            "pc_port": self.pc_port,
            "sa_url": self.sa_url,
            "sa_port": self.sa_port,
            "amap_api_key": self.amap_api_key,
            "amap_tool_mode": self.amap_tool_mode,
            "amap_mcp_sse_url": self.amap_mcp_sse_url,
            "context_restore_mode": self.context_restore_mode,
            "checkpointer_db_path": self.checkpointer_db_path,
            "agent_core_backend": self.agent_core_backend,
        }

    def save(self) -> None:
        """Save configuration to config file."""
        CONFIG_PATH.parent.mkdir(parents=True, exist_ok=True)

        # Include api_key in saved config
        full_config = {
            "base_url": self.base_url,
            "api_key": self.api_key,
            "model": self.model,
            "system_prompt": self.system_prompt,
            "max_iterations": self.max_iterations,
            "a2a": {
                "nav_url": self.nav_url,
                "pc_url": self.pc_url,
                "nav_port": self.nav_port,
                "pc_port": self.pc_port,
                "sa_url": self.sa_url,
                "sa_port": self.sa_port,
            },
            "amap": {
                "api_key": self.amap_api_key,
                "tool_mode": self.amap_tool_mode,
                "mcp_sse_url": self.amap_mcp_sse_url,
            },
            "session": {
                "context_restore_mode": self.context_restore_mode,
                "checkpointer_db_path": self.checkpointer_db_path,
            },
        }

        with open(CONFIG_PATH, "w", encoding="utf-8") as f:
            yaml.safe_dump(full_config, f)


def get_config() -> ModelConfig:
    """Get current model configuration from config file."""
    return ModelConfig()


# Pin the openjiuwen SDK trace log_path to ~/.jiuwen_agents/logs/ on first
# import so every agent's runner/session/llm/common trace files land there
# regardless of the launch cwd. See _configure_openjiuwen_logs for details.
_configure_openjiuwen_logs()

# Ensure ~/.jiuwen_agents/ and its subdirs exist, and write a sanitized
# example config.yaml on first run (no-op when one already exists).
ensure_workdir_initialized()