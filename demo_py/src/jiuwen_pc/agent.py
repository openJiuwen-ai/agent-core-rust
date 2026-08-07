"""
JiuwenPCAgent - openjiuwen ReActAgent for PC desktop control.

Specialized agent for system control, command execution, and GUI automation.
"""

import asyncio
import json
import logging
from typing import Dict, Any, Optional, AsyncIterator

# Import src.config BEFORE any openjiuwen import — see note in
# jiuwen_nav/agent.py. The SDK builds its file log handlers on first
# `import openjiuwen.*` using the default log_path (./logs/), so src.config's
# log_path pin must run first to keep traces under ~/.jiuwen_agents/logs/.
from src.config import ModelConfig, get_config

from src.jiuwen_pc._core import (
    AgentCard,
    ReActAgent,
    ReActAgentConfig,
    Runner,
)

from .rails import ToolTrackingRail, TokenTrackingRail
from .tools import create_bash_tool, create_gui_tools, create_fs_tools, create_mcp_tools

logger = logging.getLogger(__name__)


class JiuwenPCAgent:
    """
    PC control ReActAgent for system operations and GUI automation.

    Features:
    - Bash command execution (primary focus)
    - Skill execution for specialized automation tasks
    - GUI desktop automation (mouse, keyboard, screen)
    - Streaming output support
    """

    def __init__(
        self,
        config: Optional[ModelConfig] = None,
        session_id: str = "default",
        max_iterations: int = 50,
    ):
        """
        Initialize JiuwenPCAgent.

        Args:
            config: ModelConfig instance, or None to use default
            session_id: Session ID for conversation
            max_iterations: Maximum ReAct iterations
        """
        self.config = config or get_config()
        self.session_id = session_id
        self.max_iterations = max_iterations
        self._initialized = False
        self._token_tracker = None
        self._tool_tracker = None
        self._history_injected: bool = False

        # Create agent card
        self.card = AgentCard(
            id=f"jiuwen_pc_{session_id}",
            description="JiuwenPC ReActAgent specialized for PC control and GUI automation"
        )

        # Create agent config via the builder pattern (mirrors jiuwen_sa). The
        # rust ``ReActAgentConfig`` pyclass exposes ``configure_model_client``
        # / ``configure_max_iterations`` / ``configure_prompt_template`` but its
        # ``#[new]`` takes no kwargs; the pure-python ``ReActAgentConfig`` also
        # accepts ctor kwargs, but the builder form is the one shape that works
        # under BOTH backends — so pc uses it for rust/python core parity.
        self.agent_config = ReActAgentConfig()
        self.agent_config.configure_model_client(
            provider="OpenAI",
            api_key=self.config.api_key,
            api_base=self.config.base_url,
            model_name=self.config.model,
            verify_ssl=False,
        )
        self.agent_config.configure_max_iterations(max_iterations)
        self.agent_config.configure_prompt_template([
            {"role": "system", "content": self._build_system_prompt()}
        ])

        # Create ReActAgent. `configure` returns None under the rust backend
        # (the rust pyclass mutates in place) and `self` under python; call it as
        # a statement, not chained, so `self.agent` is the agent on both backends
        # (mirrors jiuwen_sa). Chaining `.configure(...)` would assign None here.
        self.agent = ReActAgent(card=self.card)
        self.agent.configure(self.agent_config)

        # Register tools
        self._register_tools()

        logger.info(f"JiuwenPCAgent initialized with session_id={session_id}")

    def _build_system_prompt(self) -> str:
        """Build system prompt for PC control agent."""
        return """You are a PC control AI assistant specialized in system operations, GUI automation, and file management.

Available tools:
1. **bash** - Execute Linux commands (PRIMARY TOOL)
2. **GUI Control** - Mouse, keyboard, and screen tools:
   - mouse_move/mouse_click/mouse_drag/mouse_scroll: 操控鼠标
   - key_type/key_press/key_tap: 输入文字和按键
   - screen_capture: 截屏（返回图片路径和 base64）
   - screen_ocr: 截屏 + OCR 识别文字（返回文字内容及坐标）
   - screen_info: 获取屏幕分辨率和鼠标位置
3. **File System** - 目录和文件操作工具：
   - fs_list_dir: 列出目录内容（可递归）
   - fs_create_dir: 创建文件夹
   - fs_change_dir: 切换工作目录
   - fs_read_file: 读取文件（自动识别 txt/json/csv）
   - fs_write_file: 写入文件（自动创建父目录，JSON 格式化保存）
   - fs_delete: 删除文件/文件夹
   - fs_rename: 重命名/移动文件
   - fs_copy: 复制文件/文件夹
   - fs_file_info: 查看文件大小、后缀、修改时间
4. **System 监控 (MCP)** - 官方 mcp-server-monitor，24 个工具，实时系统监控：
   - system_overview: 系统总览（CPU/内存/磁盘/网络/进程汇总）
   - cpu_info/cpu_history/cpu_load/cpu_temperature: CPU 状态与历史
   - memory_info/memory_layout: 内存使用与布局
   - disk_usage/disk_smart/disk_io: 磁盘容量/SMART/IO
   - network_stats/network_interfaces/network_connections/network_latency: 网络统计/接口/连接/延迟
   - process_list/process_find/process_detail: 进程列表/查找/详情
   - docker_containers/docker_images/docker_stats: Docker 容器/镜像/资源
   - system_uptime/system_users/health_check/performance_report: 运行时间/用户/健康检查/性能报告

Your primary focus is on:
- System administration and control (via bash)
- GUI desktop automation (via mouse/keyboard/screen tools)
- File and directory management (via fs tools)
- Process monitoring and management
- Script execution and automation
- System diagnostics and troubleshooting

Guidelines:
- Use bash for all text-based system operations
- Use fs tools for structured file operations (read/write/list/copy) — they return JSON with clear metadata
- Use GUI tools for desktop automation: clicking buttons, filling forms, handling dialogs
- Before GUI operations, use screen_info/screen_capture/screen_ocr to see current state
- Use fs_write_file to save results locally (e.g. navigation routes, analysis outputs)
- Be cautious with destructive operations (delete, rename) — always explain what you're doing
- For complex tasks, break them into steps and show progress
- Provide clear feedback about results"""

    def _register_tools(self) -> None:
        """Register all PC control tools."""
        # Register bash tool (primary focus)
        bash_tool = create_bash_tool()
        Runner.resource_mgr.add_tool(bash_tool, refresh=True)
        self.agent.ability_manager.add(bash_tool.card)

        # Register GUI control tools
        gui_tools = create_gui_tools()
        for tool in gui_tools:
            Runner.resource_mgr.add_tool(tool, refresh=True)
            self.agent.ability_manager.add(tool.card)

        # Register file system tools
        fs_tools = create_fs_tools()
        for tool in fs_tools:
            Runner.resource_mgr.add_tool(tool, refresh=True)
            self.agent.ability_manager.add(tool.card)

        logger.info(f"Registered {1 + len(gui_tools) + len(fs_tools)} PC tools")

    async def inject_history(self, messages) -> None:
        """Inject conversation history into agent's context on first call after restart."""
        if self._history_injected or not messages:
            return

        if not self._initialized:
            await self.initialize()

        from src.jiuwen_pc._core import UserMessage, AssistantMessage, create_agent_session

        session = create_agent_session(
            session_id=self.session_id, card=self.card
        )
        await session.pre_run(
            inputs={"query": "", "conversation_id": self.session_id}
        )

        context = await self.agent.context_engine.create_context(session=session)

        for msg in messages:
            role, content = msg.get("role", ""), msg.get("content", "")
            if role == "user" and content:
                await context.add_messages(UserMessage(content=content))
            elif role == "assistant" and content:
                await context.add_messages(AssistantMessage(content=content))

        await self.agent.context_engine.save_contexts(session)
        await session.commit()

        self._history_injected = True
        logger.info(f"Injected {len(messages)} history messages for session {self.session_id}")

    async def initialize(self) -> None:
        """Register tracking rails for streaming output."""
        if self._initialized:
            return
        self._tool_tracker = ToolTrackingRail()
        self._token_tracker = TokenTrackingRail()
        await self.agent.register_rail(self._tool_tracker)
        await self.agent.register_rail(self._token_tracker)

        # Register this agent's stdio MCP servers (config.yaml mcp.pc.servers
        # — currently the `system` server: CPU/memory/disk/network/process/
        # docker monitoring). The set is declarative in config; add more
        # *name references under mcp.pc.servers to give this agent extra
        # stdio tools. Fault-tolerant: a failing server is skipped, not fatal.
        await self._register_mcp_tools()

        self._initialized = True
        logger.info(f"JiuwenPCAgent rails registered, session_id={self.session_id}")

    async def _register_mcp_tools(self) -> None:
        """Register the PC-category stdio MCP servers' tools onto this agent."""
        pc_servers = self.config.mcp_servers("pc")
        if not pc_servers:
            return
        try:
            mcp_tools = await create_mcp_tools(pc_servers)
            for tool in mcp_tools:
                Runner.resource_mgr.add_tool(tool, refresh=True)
                self.agent.ability_manager.add(tool.card)
            logger.info(f"Registered {len(mcp_tools)} PC-category MCP tools "
                        f"(servers: {list(pc_servers.keys())})")
        except Exception as e:
            logger.warning("PC MCP tools registration failed (non-fatal): %s", e)

    def get_stats(self) -> Dict[str, Any]:
        """Return task execution statistics."""
        token_summary = self._token_tracker.get_summary() if self._token_tracker else {}
        return {
            "model_calls": token_summary.get("model_calls", 0),
            "input_tokens": token_summary.get("input_tokens", 0),
            "output_tokens": token_summary.get("output_tokens", 0),
            "total_tokens": token_summary.get("total_tokens", 0),
        }

    async def invoke(self, message: str) -> Dict[str, Any]:
        """
        Invoke agent with message (non-streaming).

        Args:
            message: User message

        Returns:
            Response dict with output and metadata
        """
        if not self._initialized:
            await self.initialize()

        inputs = {
            "query": message,
            "conversation_id": self.session_id
        }

        try:
            result = await self.agent.invoke(inputs)
            # rust/python core parity: python returns dict; rust bridge should
            # too (see PyReActAgent.invoke). Defend like stream() does for payload.
            output = result.get("output", "") if isinstance(result, dict) else str(result)

            return {
                "success": True,
                "response": output,
                "session_id": self.session_id,
            }
        except Exception as e:
            logger.error(f"Invoke error: {e}", exc_info=True)
            return {
                "success": False,
                "error": str(e),
                "session_id": self.session_id,
            }

    async def stream(self, message: str) -> AsyncIterator[Dict[str, Any]]:
        """
        Stream agent response.

        Args:
            message: User message

        Yields:
            Stream chunks with content
        """
        if not self._initialized:
            await self.initialize()
        inputs = {
            "query": message,
            "conversation_id": self.session_id
        }
        logger.debug("stream start: session=%s msg_len=%d", self.session_id, len(message))

        try:
            async for chunk in self.agent.stream(inputs):
                chunk_type = getattr(chunk, 'type', 'unknown')
                payload = getattr(chunk, 'payload', {})
                logger.debug("stream chunk: type=%s", chunk_type)

                if chunk_type == "llm_output":
                    content = payload.get("content", "") if isinstance(payload, dict) else ""
                    if content:
                        yield {"type": "stream", "content": content}

                elif chunk_type == "llm_reasoning":
                    content = payload.get("content", "") if isinstance(payload, dict) else str(payload)
                    if content:
                        yield {"type": "reasoning", "content": content}

                elif chunk_type == "tool_call":
                    payload_data = payload if isinstance(payload, dict) else {}
                    logger.debug("stream yield tool_call: id=%s name=%s", payload_data.get("tool_call_id", ""), payload_data.get("tool_name", ""))
                    yield {
                        "type": "tool_call",
                        "id": payload_data.get("tool_call_id", ""),
                        "name": payload_data.get("tool_name", ""),
                        "arguments": payload_data.get("tool_args", {}),
                    }

                elif chunk_type == "tool_result":
                    payload_data = payload if isinstance(payload, dict) else {}
                    logger.debug("stream yield tool_result: id=%s name=%s", payload_data.get("tool_call_id", ""), payload_data.get("tool_name", ""))
                    yield {
                        "type": "tool_result",
                        "tool_call_id": payload_data.get("tool_call_id", ""),
                        "name": payload_data.get("tool_name", ""),
                        "result": payload_data.get("tool_result", ""),
                    }

                elif chunk_type == "answer":
                    output = payload.get("output", "") if isinstance(payload, dict) else ""
                    logger.debug("stream yield done: response_len=%d", len(output) if isinstance(output, str) else 0)
                    yield {"type": "done", "response": output}

                elif chunk_type == "error":
                    error_msg = payload.get("output", "") if isinstance(payload, dict) else str(payload)
                    logger.debug("stream yield error: %s", error_msg)
                    yield {"type": "error", "message": error_msg}

        except Exception as e:
            logger.error(f"Stream error: {e}", exc_info=True)
            yield {"type": "error", "message": str(e)}


def create_jiuwen_pc_agent(
    config: Optional[ModelConfig] = None,
    session_id: str = "default",
) -> JiuwenPCAgent:
    """
    Create a JiuwenPCAgent instance.

    Args:
        config: ModelConfig or None to use default
        session_id: Session ID

    Returns:
        JiuwenPCAgent instance
    """
    return JiuwenPCAgent(config=config, session_id=session_id)