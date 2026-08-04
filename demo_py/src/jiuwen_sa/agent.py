"""
JiuwenSAAgent — ReActAgent-based agent with streaming support.

Uses openjiuwen core ReActAgent directly (no harness dependency).
Features:
- Streaming output (llm_output, reasoning, tool_call, tool_result)
- Skill support via custom SkillTool/ReadFileTool/CodeTool
- A2A remote agent tools (SSE + polling)
- Tool/token tracking via lightweight rails
"""

import json
import logging
from pathlib import Path
from typing import Dict, Any, Optional, AsyncIterator, List


from src.jiuwen_sa._core import (
    Runner,
    AgentCard,
    ReActAgent,
    ReActAgentConfig,
    SysOperationCard,
    OperationMode,
    LocalWorkConfig,
    OutputSchema,
)

from src.config import ModelConfig, get_config
from src.jiuwen_sa.tools import create_bash_tool, create_browser_tools, create_a2a_nav_tool, create_a2a_pc_tool, create_mcp_tools
from src.jiuwen_sa.tools.skill_tools import create_skill_tools, discover_skills
from src.jiuwen_sa.rails import ToolTrackingRail, TokenTrackingRail


class SimpleWorkspace:
    """Minimal workspace replacement — no harness dependency."""

    def __init__(self, root_path: str = ".", language: str = "cn"):
        self.root_path = root_path
        self.language = language

logger = logging.getLogger(__name__)

SKILLS_DIR = Path.home() / ".jiuwen_agents" / "skills"


class JiuwenSAAgent:
    """ReActAgent-based agent with streaming support."""

    def __init__(
        self,
        config: Optional[ModelConfig] = None,
        session_id: str = "default",
        max_iterations: int = 50,
    ):
        self.config = config or get_config()
        self.session_id = session_id
        self.max_iterations = max_iterations
        self._sys_operation_id: Optional[str] = None
        self._initialized = False
        self._agent: Optional[ReActAgent] = None
        self._tools: List[Any] = []
        self._skill_tools: List[Any] = []
        self._tool_call_counter: int = 0
        self._last_tool_call_id: Optional[str] = None
        # FIFO queue of tool_call ids awaiting a matching tool_result.
        # openjiuwen tool_result chunks carry no call-id, so we pair by order:
        # the Nth result maps to the Nth call. Parallel calls arrive as
        # call,call,result,result — without this queue both results would
        # wrongly attach to the last call id.
        self._pending_tool_call_ids: list = []
        self._token_tracker: Optional[TokenTrackingRail] = None
        # Chunk-based token accumulator. The rust core emits one llm_usage
        # chunk per LLM call (final accumulated usage) and does NOT fire the
        # rail after_model_call hook, so TokenTrackingRail stays 0 under the
        # rust backend. We accumulate here from the chunk stream instead —
        # the only reliable source under rust. Reset in stream().
        self._chunk_model_calls: int = 0
        self._chunk_input_tokens: int = 0
        self._chunk_output_tokens: int = 0
        self._history_injected: bool = False

    async def initialize(self) -> None:
        """Initialize ReActAgent with tools and skills."""
        if self._initialized:
            return

        # 1. Create sys_operation for skill tools
        sysop_card = SysOperationCard(
            mode=OperationMode.LOCAL,
            work_config=LocalWorkConfig(work_dir=None),
        )
        Runner.resource_mgr.add_sys_operation(sysop_card)
        self._sys_operation_id = sysop_card.id

        # 2. Create and register tools
        self._tools = []

        # Bash tool
        bash_tool = create_bash_tool()
        Runner.resource_mgr.add_tool(bash_tool, refresh=True)
        self._tools.append(bash_tool)

        # Browser tools
        browser_tools = create_browser_tools()
        for tool in browser_tools:
            Runner.resource_mgr.add_tool(tool, refresh=True)
            self._tools.append(tool)

        # A2A remote agent tools
        nav_tool = create_a2a_nav_tool(self.config.nav_url)
        Runner.resource_mgr.add_tool(nav_tool, refresh=True)
        self._tools.append(nav_tool)

        ctrl_tool = create_a2a_pc_tool(self.config.pc_url)
        Runner.resource_mgr.add_tool(ctrl_tool, refresh=True)
        self._tools.append(ctrl_tool)

        # 3. Skill tools (SkillTool, ReadFileTool, CodeTool)
        self._skill_tools = create_skill_tools(self._sys_operation_id)
        for tool in self._skill_tools:
            Runner.resource_mgr.add_tool(tool, refresh=True)
            self._tools.append(tool)

        # 3b. Standard official MCP tools for the SA category
        # (filesystem/git/fetch/sqlite/time/...), from config.yaml mcp.sa.servers.
        # Each tool name is prefixed with the server name (e.g.
        # filesystem_read_file). Fault-tolerant: a failing server is skipped.
        # The server set is declarative in config — no hardcoded excludes here.
        try:
            mcp_tools = await create_mcp_tools(self.config.mcp_servers("sa"))
            for tool in mcp_tools:
                Runner.resource_mgr.add_tool(tool, refresh=True)
                self._tools.append(tool)
        except Exception as e:
            logger.warning("MCP tools registration failed (non-fatal): %s", e)

        # 4. Build skill prompt section
        skill_prompt_section = ""
        skills = discover_skills()
        if skills:
            skill_lines = []
            for idx, skill in enumerate(skills):
                skill_lines.append(f"{idx + 1}. {skill['name']}: {skill['description']}")
            skill_prompt_section = (
                "\n\n## 可用技能 (Skills)\n"
                "你可以使用 skill_tool 工具查看技能详情，然后用 execute_code 或 bash 执行技能中的代码。\n"
                "可用技能列表:\n"
                + "\n".join(skill_lines)
            )

        # 5. Build system prompt
        system_prompt = (
            "你是一个智能助手，拥有本地工具和专业远程 agent。\n\n"
            "## 重要：必须委托专业 agent\n"
            "遇到以下类型的问题，你必须调用对应的远程 agent，不要自己回答或用其他工具：\n"
            "- 导航/路线/驾车/怎么走/从A到B/出行规划 → 必须调用 call_jiuwen_nav\n"
            "- 系统命令/文件管理/进程监控/自动化/桌面操控 → 必须调用 call_jiuwen_pc\n\n"
            "## call_jiuwen_nav 用法\n"
            "query 字段应包含完整的导航需求，如：\n"
            "- \"规划从北京到西安的驾车路线\"\n"
            "- \"从天安门开车到颐和园怎么走\"\n"
            "- \"北京西站到上海虹桥站驾车导航\"\n\n"
            "## call_jiuwen_pc 用法\n"
            "query 字段应包含具体的系统操作或桌面操控需求，如：\n"
            "- \"查看磁盘使用情况\"\n"
            "- \"列出 /home 目录文件\"\n"
            "- \"截个屏看看\"\n"
            "- \"把鼠标移到 (500, 300) 并点击\"\n\n"
            "## 本地工具（仅用于非导航、非系统控制的任务）\n"
            "bash: 执行简单命令\n"
            "browser_search/navigate: 搜索网页信息\n"
            "skill_tool: 查看技能详情\n"
            "read_file: 读取文件内容\n"
            "execute_code: 执行代码片段\n\n"
            "## 标准 MCP 工具（官方 Model Context Protocol server，工具名带 server 前缀）\n"
            "- filesystem_*：本地文件系统读写、目录遍历、文件搜索（限定 ~/code/hupii_agent 目录）\n"
            "- git_*：本地 git 仓库操作（查看 log/status/diff/branch 等，仓库 ~/code/hupii_agent）\n"
            "- fetch：抓取网页 URL 并转成 markdown（联网读文档/接口数据时用）\n"
            "- sqlite_*：本地 SQLite 数据库读写（库 ~/.jiuwen_agents/mcp.db，可建表/查询）\n"
            "- time_*：获取当前时间、时区转换、日期计算\n"
            "- tavily：联网搜索/网页抽取/站点地图/爬虫（tavily-search/extract/map/crawl/research），实时网页信息检索首选，优于 browser_search\n"
            "- pdf：PDF 解析（list_pdfs/read_pdf_bytes/display_pdf/interact），支持远程 URL PDF 的分页字节读取、文本与表格抽取；本地 PDF 暂用 bash+python 处理\n"
            "- markdown：Markdown 文档结构化解析（list_files/search_docs/get_section/list_headings/find_code_blocks/get_frontmatter），按目录/文件路径查询\n"
            "- excel：Excel/CSV 读取（read_excel，返回表名/表头/前10行数据）\n"
            "- cron：定时任务管理（add_task/add_ai_task/add_http_task/list_tasks/run_task/enable/disable/get_task_result），需定时触发 Agent 工作流或周期执行命令时用\n"
            "遇到文件读写、git 仓库查询、抓取网页、SQLite 操作、时间查询、联网搜索、PDF/MD/Excel 解析、定时任务等需求时，优先使用对应的 MCP 工具。系统监控（CPU/内存/磁盘/网络/进程/Docker）已移至 jiuwen_pc agent，如需请委托 call_jiuwen_pc。\n\n"
            "规则：用户提到路线、导航、驾车、怎么走等关键词时，优先调用 call_jiuwen_nav。\n"
            "用户提到系统命令、桌面操控、截图、OCR等关键词时，优先调用 call_jiuwen_pc。\n"
            "重要：不要重复调用同一个工具！每个工具在一次对话中只需调用一次，拿到结果后直接回答用户。\n"
            + skill_prompt_section
        )

        # 6. Create ReActAgent config
        react_config = ReActAgentConfig()
        react_config.configure_model_client(
            provider="OpenAI",
            api_key=self.config.api_key,
            api_base=self.config.base_url,
            model_name=self.config.model,
            verify_ssl=False,
        )
        react_config.configure_max_iterations(self.max_iterations)
        react_config.configure_prompt_template([
            {"role": "system", "content": system_prompt}
        ])
        react_config.workspace = SimpleWorkspace(
            root_path=str(Path.cwd()),
            language="cn"
        )
        react_config.sys_operation_id = self._sys_operation_id

        # 8. Create ReActAgent
        agent_card = AgentCard(
            id=f"jiuwen_sa_{self.session_id}",
            name="jiuwen-sa",
            description="JiuwenSA ReActAgent with streaming"
        )

        agent = ReActAgent(agent_card)
        agent.configure(react_config)

        # 9. Register tool cards into agent's ability_manager
        for tool in self._tools:
            agent.ability_manager.add(tool.card)

        # 10. Add tracking rails (async registration)
        self._token_tracker = TokenTrackingRail()
        tool_tracker = ToolTrackingRail()
        await agent.register_rail(tool_tracker)
        await agent.register_rail(self._token_tracker)

        self._agent = agent
        logger.info(f"ReActAgent created with {len(self._tools)} tools")
        self._initialized = True

    async def inject_history(self, messages: List[Dict[str, str]]) -> None:
        """Inject conversation history into agent's context on first call after restart.

        Creates a session with the same session_id, adds history messages to
        the context, and saves the state to the checkpointer. When stream()
        later creates a session, pre_run() → recover() will restore this state.
        """
        if self._history_injected or not messages:
            return

        if not self._initialized:
            await self.initialize()

        from src.jiuwen_sa._core import UserMessage, AssistantMessage, create_agent_session

        session = create_agent_session(
            session_id=self.session_id, card=self._agent.card
        )
        await session.pre_run(
            inputs={"query": "", "conversation_id": self.session_id}
        )

        context = await self._agent.context_engine.create_context(session=session)

        for msg in messages:
            role, content = msg.get("role", ""), msg.get("content", "")
            if role == "user" and content:
                await context.add_messages(UserMessage(content=content))
            elif role == "assistant" and content:
                await context.add_messages(AssistantMessage(content=content))

        await self._agent.context_engine.save_contexts(session)
        await session.commit()

        self._history_injected = True
        logger.info(f"Injected {len(messages)} history messages for session {self.session_id}")

    async def invoke(self, message: str) -> Dict[str, Any]:
        """Non-streaming invoke."""
        if not self._initialized:
            await self.initialize()

        inputs = {
            "query": message,
            "conversation_id": self.session_id,
        }

        try:
            result = await self._agent.invoke(inputs)
            output = result.get("output", "")

            return {
                "success": True,
                "response": output,
                "session_id": self.session_id,
            }
        except Exception as e:
            logger.error(f"Invoke error: %s", e, exc_info=True)
            return {
                "success": False,
                "error": str(e),
                "session_id": self.session_id,
            }

    async def stream(self, message: str) -> AsyncIterator[Dict[str, Any]]:
        """Streaming output via ReActAgent.stream()."""
        if not self._initialized:
            await self.initialize()

        inputs = {
            "query": message,
            "conversation_id": self.session_id,
        }

        self._tool_call_counter = 0
        self._pending_tool_call_ids = []
        self._reasoning_buffer = []  # Accumulate reasoning content for reasoning models
        # Reset chunk-based token stats for this run.
        self._chunk_model_calls = 0
        self._chunk_input_tokens = 0
        self._chunk_output_tokens = 0
        logger.debug("stream start: session=%s msg_len=%d", self.session_id, len(message))

        try:
            async for chunk in self._agent.stream(inputs):
                logger.debug(
                    "stream raw chunk: type=%s py_id=%s",
                    getattr(chunk, 'type', 'unknown'), id(chunk),
                )
                parsed = self._parse_chunk(chunk)
                if parsed:
                    yield parsed

        except Exception as e:
            logger.error("Stream error: %s", e, exc_info=True)
            yield {"type": "error", "message": str(e)}

    def _parse_chunk(self, chunk: OutputSchema) -> Optional[Dict[str, Any]]:
        """Parse OutputSchema chunk to dict for WebSocket.

        Handles reasoning models (like DeepSeek) where all content comes
        through llm_reasoning chunks and llm_output/answer is empty.
        """
        chunk_type = getattr(chunk, 'type', 'unknown')
        payload = getattr(chunk, 'payload', {})
        logger.debug("_parse_chunk chunk_type=%s py_id=%s", chunk_type, id(chunk))

        if chunk_type == "llm_output":
            content = payload.get("content", "") if isinstance(payload, dict) else str(payload)
            if content:
                return {"type": "stream", "content": content}

        elif chunk_type == "llm_reasoning":
            content = payload.get("content", "") if isinstance(payload, dict) else str(payload)
            if content:
                self._reasoning_buffer.append(content)
                return {"type": "reasoning", "content": content}

        elif chunk_type == "answer":
            output = payload.get("output", "") if isinstance(payload, dict) else str(payload)
            # For reasoning models (e.g. DeepSeek), the answer payload may be empty
            # because all content went through reasoning_content. Use accumulated
            # reasoning as fallback so the final response isn't empty.
            if not output and self._reasoning_buffer:
                output = "".join(self._reasoning_buffer)
            logger.debug("answer/done: tool_call_counter=%d pending=%d", self._tool_call_counter, len(self._pending_tool_call_ids))
            return {"type": "done", "response": output}

        elif chunk_type == "error":
            error_msg = payload.get("output", "") if isinstance(payload, dict) else str(payload)
            logger.debug("error chunk: %s", error_msg)
            return {"type": "error", "message": error_msg}

        elif chunk_type == "tool_call":
            payload_data = payload if isinstance(payload, dict) else {}
            tool_name = payload_data.get("tool_name", "")
            tool_args = payload_data.get("tool_args", {})
            # Count every tool_call chunk as a real call — if the model emits
            # the same call twice, that's the model's behavior and we report
            # it truthfully (no suppression). StatsCard reflects real calls.
            self._tool_call_counter += 1
            call_id = f"tc-{self._tool_call_counter}"
            logger.debug(
                "_parse_chunk tool_call #%d: py_id=%s name=%s args_keys=%s payload=%s",
                self._tool_call_counter, id(chunk), tool_name,
                list(tool_args.keys()) if isinstance(tool_args, dict) else type(tool_args).__name__,
                str(payload_data)[:300],
            )
            self._pending_tool_call_ids.append(call_id)
            self._last_tool_call_id = call_id
            return {
                "type": "tool_call",
                "id": call_id,
                "name": tool_name,
                "arguments": tool_args,
            }

        elif chunk_type == "tool_result":
            payload_data = payload if isinstance(payload, dict) else {}
            # Pair result with its call by FIFO order (openjiuwen tool_result
            # chunks carry no call-id). Falls back to last call id if queue
            # is empty (e.g. result without a preceding call).
            if self._pending_tool_call_ids:
                result_call_id = self._pending_tool_call_ids.pop(0)
            else:
                result_call_id = self._last_tool_call_id or "tc-0"
            logger.debug(
                "_parse_chunk tool_result: paired_call_id=%s name=%s remaining_pending=%d",
                result_call_id, payload_data.get("tool_name", ""), len(self._pending_tool_call_ids),
            )
            return {
                "type": "tool_result",
                "tool_call_id": result_call_id,
                "name": payload_data.get("tool_name", ""),
                "result": payload_data.get("tool_result", ""),
            }

        elif chunk_type == "llm_usage":
            # Token usage per LLM call, emitted by the rust core as an
            # llm_usage chunk (payload = UsageMetadata.to_json()). The
            # TokenTrackingRail does NOT receive after_model_call under the
            # rust backend (the rail python hooks aren't fired — see
            # openjiuwenrust rail/base.py), so we accumulate here directly
            # from the chunk stream. Consumed (not forwarded) so the SSE/
            # WS stream stays delta/reasoning/tool_call/tool_result/done.
            self._on_llm_usage(payload)
            return None

        return None

    def _on_llm_usage(self, payload: Any) -> None:
        """Accumulate token usage from an llm_usage chunk payload.

        The rust core emits one llm_usage chunk per LLM call carrying
        UsageMetadata.to_json() (input_tokens / output_tokens / total_tokens
        / cache_tokens / model_name). The rail after_model_call hook is not
        fired under the rust backend, so this chunk path is the only reliable
        source of token stats.
        """
        if not isinstance(payload, dict):
            return
        self._chunk_model_calls += 1
        self._chunk_input_tokens += int(payload.get("input_tokens", 0) or 0)
        self._chunk_output_tokens += int(payload.get("output_tokens", 0) or 0)
        logger.debug(
            "llm_usage accumulated: call=%d in=%d out=%d",
            self._chunk_model_calls, self._chunk_input_tokens, self._chunk_output_tokens,
        )

    def get_stats(self) -> Dict[str, Any]:
        """Return task execution statistics.

        Token/model-call stats come from the chunk-based accumulator
        (llm_usage chunks), which works under the rust backend. The
        TokenTrackingRail is a no-op under rust (after_model_call is not
        fired) and is kept only for the python-core fallback.
        """
        rail_summary = self._token_tracker.get_summary() if self._token_tracker else {}
        model_calls = max(self._chunk_model_calls, rail_summary.get("model_calls", 0))
        input_tokens = max(self._chunk_input_tokens, rail_summary.get("input_tokens", 0))
        output_tokens = max(self._chunk_output_tokens, rail_summary.get("output_tokens", 0))
        total_tokens = input_tokens + output_tokens
        return {
            "model_calls": model_calls,
            "tool_calls": self._tool_call_counter,
            "input_tokens": input_tokens,
            "output_tokens": output_tokens,
            "total_tokens": total_tokens,
        }


async def create_jiuwen_sa_agent(
    config: Optional[ModelConfig] = None,
    session_id: str = "default",
) -> JiuwenSAAgent:
    """Create and initialize JiuwenSAAgent."""
    agent = JiuwenSAAgent(config=config, session_id=session_id)
    await agent.initialize()
    return agent