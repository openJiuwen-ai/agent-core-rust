"""
JiuwenNavAgent - openjiuwen ReActAgent for Navigation tasks.

Specialized agent for navigation, route planning, POI search, weather, and map queries.
16 tools across 7 groups covering geocode, route, distance, district, POI, weather.
"""

import asyncio
import json
import logging
from typing import Dict, Any, Optional, AsyncIterator

# Import src.config BEFORE any openjiuwen import: the SDK builds its file
# log handlers on first `import openjiuwen.*` using the default log_path
# (./logs/, relative to cwd — produces stray <cwd>/logs/ trees). src.config's
# import-time call to _configure_openjiuwen_logs pins log_path to
# ~/.jiuwen_agents/logs/, but only if it runs first. Keep src.config above
# the openjiuwen imports below.
from src.config import ModelConfig, get_config

from src.jiuwen_nav._core import (
    AGENT_CORE_BACKEND,
    AgentCard,
    ReActAgent,
    ReActAgentConfig,
    Runner,
)

from .rails import ToolTrackingRail, TokenTrackingRail
from .tools import create_all_nav_tools

logger = logging.getLogger(__name__)


class JiuwenNavAgent:
    """
    Navigation-focused ReActAgent with 16 map tools across 7 groups.

    Tools:
    - geocode/regeocode/batch_geo: 地址解析
    - driving/walking/transit/biking/truck: 路线规划
    - distance_straight/distance_driving: 距离测算
    - district: 行政区域
    - poi_around/poi_text/poi_detail: POI搜索
    - weather/traffic_status: 出行辅助
    """

    def __init__(
        self,
        config: Optional[ModelConfig] = None,
        session_id: str = "default",
        max_iterations: int = 50,
        tool_mode: Optional[str] = None,
    ):
        """
        Initialize JiuwenNavAgent.

        Args:
            config: ModelConfig instance, or None to use default
            session_id: Session ID for conversation
            max_iterations: Maximum ReAct iterations
            tool_mode: "local" (16 self-built tools) or "mcp_sse" (高德官方 MCP Server).
                       Defaults to config.amap_tool_mode.
        """
        self.config = config or get_config()
        self.session_id = session_id
        self.max_iterations = max_iterations
        self.tool_mode = tool_mode or self.config.amap_tool_mode
        self._initialized = False
        self._token_tracker = None
        self._tool_tracker = None
        self._mcp_server_id: str = ""  # for mcp_sse mode
        self._history_injected: bool = False

        # Create agent card
        self.card = AgentCard(
            id=f"jiuwen_nav_{session_id}",
            description="JiuwenNav ReActAgent with 16 map/navigation tools"
        )

        # Create agent config via the builder pattern (mirrors jiuwen_sa). The
        # rust ``ReActAgentConfig`` pyclass exposes ``configure_model_client``
        # / ``configure_max_iterations`` / ``configure_prompt_template`` but its
        # ``#[new]`` takes no kwargs; the pure-python ``ReActAgentConfig`` also
        # accepts ctor kwargs, but the builder form is the one shape that works
        # under BOTH backends — so nav uses it for rust/python core parity.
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

        logger.info(f"JiuwenNavAgent initialized with session_id={session_id}")

    def _build_system_prompt(self) -> str:
        """Build system prompt based on tool_mode."""
        if self.tool_mode == "mcp_sse":
            return self._build_mcp_sse_prompt()
        return self._build_local_prompt()

    def _build_mcp_sse_prompt(self) -> str:
        """System prompt for 高德官方 MCP SSE tools."""
        return """你是一个专注地图导航和出行的AI助手，通过高德官方 MCP Server 提供地图能力。

## 核心规则
1. 涉及地图、导航、出行、地址、天气的问题，必须调用对应工具，不要自己猜测
2. 地址类问题先调 maps_geo 获取坐标，路线类问题调对应路线工具
3. 地名输入用中文即可，工具会自动处理
4. **少轮次**：拿到足够回答用户的信息后立即总结，不要反复搜索
5. **沿途服务区/加油站等**：驾车路线规划后，最多选路线上 2～3 个关键途经点各做一次 maps_around_search（关键词如「服务区」）；禁止对大量途经点逐个周边搜索；不要再额外多轮 text_search 重复查同一类 POI

## 可用工具（高德 MCP Server 提供）

### 地址与坐标
- **maps_geo** — 地址→坐标（地理编码）
- **maps_regeocode** — 坐标→地址（逆地理编码）

### 路线规划
- **maps_direction_driving** — 驾车路线规划
- **maps_direction_transit** — 公交/地铁路线规划
- **maps_direction_walking** — 步行路线规划
- **maps_direction_bicycling** — 骑行路线规划

### POI 搜索
- **maps_text_search** — 关键词搜索POI
- **maps_around_search** — 周边搜索POI
- **maps_search_detail** — POI详情查询

### 其他
- **maps_weather** — 天气查询
- **maps_district** — 行政区域查询
- **maps_distance** — 距离测量

## 工具选择指南
- 路线 → 根据出行方式选 driving/transit/walking/bicycling
- 地址/在哪 → maps_geo
- 坐标对应什么地方 → maps_regeocode
- 周边设施 → maps_around_search（有坐标）或 maps_text_search（关键字）；沿途类需求遵守上方「少轮次」规则
- 天气 → maps_weather
- 路况 → maps_weather 或 maps_direction_driving（含路况信息）
- 行政区 → maps_district
- 距离 → maps_distance

非地图/导航/出行问题 → 简要说明无法处理，建议用户咨询其他 agent。"""

    def _build_local_prompt(self) -> str:
        """System prompt for 16 self-built local tools."""
        return """你是一个专注地图导航和出行的AI助手，拥有16个高德地图工具。

## 核心规则
1. 涉及地图、导航、出行、地址、天气的问题，必须调用对应工具，不要自己猜测
2. 地址类问题先调 geocode，路线类问题调对应路线工具，POI问题调POI工具
3. 地名输入用中文即可，工具会自动转为坐标

## 可用工具（7组16个）

### 1. 地址解析（3个）
- **geocode** — 地址→坐标+标准结构化地址。如"西安锦业路华为黎曼实验室"→坐标+省市区街道
- **regeocode** — 坐标→地址+附近POI。如"108.9,34.2"→西安+附近兴趣点
- **batch_geo** — 批量地址编码。如"天安门;颐和园;故宫"→多坐标

### 2. 路线规划（5个）
- **driving_route** — 驾车路线（支持途经点、策略选择）。如"北京到西安，途经洛阳"
- **walking_route** — 步行路线（人行道、天桥）。如"天安门步行到颐和园"
- **transit_route** — 公交地铁（含票价、首末班）。如"北京西站到上海虹桥坐地铁"
- **biking_route** — 骑行路线（避开机动车大路）。如"骑车到公园"
- **truck_route** — 货车路线（限高限重过滤）。如"货车从西安到成都"

### 3. 距离测算（2个）
- **distance_straight** — 两点直线距离（输入经纬度）。如"108.9,34.2 和 116.4,39.9 距离"
- **distance_driving** — 行驶距离估算（输入地名）。如"西安到北京开车多远"

### 4. 行政区域（1个）
- **district** — 省市区县查询+中心坐标。如"西安有哪些区"

### 5. POI搜索（3个）
- **poi_around** — 周边POI（酒店/加油站/停车场/餐厅/医院/充电桩）。如"西安北站附近有什么酒店"
- **poi_text** — 关键字全局搜索。如"西安华为研究所在哪"
- **poi_detail** — POI详情（营业时间、配套设施）。需先从poi_around/poi_text获取ID

### 6. 出行辅助（2个）
- **weather** — 天气查询（实时+3天预报）。如"西安天气怎么样"
- **traffic_status** — 交通路况（拥堵等级）。如"西安现在路况如何"

## 工具选择指南
- 用户问路线 → 判断出行方式：驾车→driving_route，步行→walking_route，公交→transit_route，骑行→biking_route，货车→truck_route
- 用户问地址/在哪 → geocode
- 用户问坐标对应什么地方 → regeocode
- 用户问距离 → distance_driving（地名）或 distance_straight（已有坐标）
- 用户问周边设施 → poi_around（有坐标）或 poi_text（关键字搜索）
- 用户问天气 → weather
- 用户问路况 → traffic_status
- 用户问行政区划 → district

非地图/导航/出行问题 → 简要说明无法处理，建议用户咨询其他 agent。"""

    def _register_tools(self) -> None:
        """Register navigation tools based on tool_mode."""
        config = get_config()

        if self.tool_mode == "mcp_sse":
            # MCP SSE mode — register async in initialize()
            logger.info(f"Tool mode: mcp_sse — tools will be registered during initialize()")
        else:
            # Local mode — register 16 self-built LocalFunction tools
            nav_tools = create_all_nav_tools(amap_key=config.amap_api_key)
            for tool in nav_tools:
                Runner.resource_mgr.add_tool(tool, refresh=True)
                self.agent.ability_manager.add(tool.card)
            logger.info(f"Registered {len(nav_tools)} local navigation tools (tool_mode={self.tool_mode})")

    async def inject_history(self, messages) -> None:
        """Inject conversation history into agent's context on first call after restart."""
        if self._history_injected or not messages:
            return

        if not self._initialized:
            await self.initialize()

        from src.jiuwen_nav._core import UserMessage, AssistantMessage, create_agent_session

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
        """Register tracking rails and MCP tools (for mcp_sse mode)."""
        if self._initialized:
            return

        # For mcp_sse mode, register the official amap MCP server.
        # Backend dispatch:
        # - rust: the rust `PyResourceMgr` has no `add_mcp_server` / `_id_to_card`
        #   (those are python-core `ResourceMgr` only). Instead route through
        #   `create_rust_mcp_tools` (a `PyMcpClient` per server → connect →
        #   list_tools → `RustMcpTool`), then `Runner.resource_mgr.add_tool` +
        #   `ability_manager.add(card)` — the same path jiuwen_sa uses under
        #   rust. amap is reached over streamable_http (its /sse endpoint is
        #   being phased out); the /mcp streamable_http endpoint is current.
        # - python: use openjiuwen's built-in `ResourceMgr.add_mcp_server` +
        #   `_id_to_card` (the original path). client_type stays "sse" here —
        #   the python `mcp` SDK speaks SSE to amap's /sse endpoint fine.
        if self.tool_mode == "mcp_sse":
            config = get_config()
            if AGENT_CORE_BACKEND == "rust":
                from src.jiuwen_nav.tools.rust_mcp_tool import create_rust_mcp_tools

                url = config.amap_mcp_url
                if not url:
                    logger.error("mcp_sse mode requires amap mcp url or amap_api_key in config")
                    raise ValueError("mcp_sse mode requires amap mcp url or amap_api_key")

                amap_tools = await create_rust_mcp_tools(
                    "amap", {"transport": "streamable_http", "url": url}
                )
                for tool in amap_tools:
                    Runner.resource_mgr.add_tool(tool, refresh=True)
                    self.agent.ability_manager.add(tool.card)
                logger.info(
                    f"Registered {len(amap_tools)} amap MCP tools (rust, streamable_http) "
                    f"in ability_manager"
                )
            else:
                from src.jiuwen_nav._core import McpServerConfig

                mcp_sse_url = config.amap_mcp_sse_url
                if not mcp_sse_url and config.amap_api_key:
                    mcp_sse_url = f"https://mcp.amap.com/sse?key={config.amap_api_key}"
                if not mcp_sse_url:
                    logger.error("mcp_sse mode requires amap_mcp_sse_url or amap_api_key in config")
                    raise ValueError("mcp_sse mode requires amap_mcp_sse_url or amap_api_key")

                server_config = McpServerConfig(
                    server_name="amap",
                    server_path=mcp_sse_url,
                    client_type="sse",
                )

                result = await Runner.resource_mgr.add_mcp_server(server_config)
                if result.is_err():
                    error = result.error()
                    logger.error(f"Failed to add amap MCP server: {error}")
                    raise error

                self._mcp_server_id = result._value
                logger.info(f"Added amap MCP server, server_id={self._mcp_server_id}")

                # Register MCP tool cards (McpToolCard) into agent's ability_manager
                mcp_cards = [
                    card for id, card in Runner.resource_mgr._id_to_card.items()
                    if id.startswith(f"{self._mcp_server_id}.amap.")
                ]
                for card in mcp_cards:
                    self.agent.ability_manager.add(card)
                logger.info(f"Registered {len(mcp_cards)} MCP tool cards in ability_manager")

        # Register any stdio MCP servers configured for the nav category
        # (config.yaml mcp.nav.servers — empty by default; amap runs via the
        # official MCP server above and is NOT a stdio server). Fault-tolerant:
        # a failing server is skipped, not fatal.
        await self._register_stdio_mcp_tools()

        # Register tracking rails
        self._tool_tracker = ToolTrackingRail()
        self._token_tracker = TokenTrackingRail()
        await self.agent.register_rail(self._tool_tracker)
        await self.agent.register_rail(self._token_tracker)
        self._initialized = True
        logger.info(f"JiuwenNavAgent initialized, session_id={self.session_id}, tool_mode={self.tool_mode}")

    async def _register_stdio_mcp_tools(self) -> None:
        """Register the nav-category stdio MCP servers' tools (in addition to
        the amap SSE tools). Empty by default — see config.yaml mcp.nav.servers."""
        nav_servers = self.config.mcp_servers("nav")
        if not nav_servers:
            return
        try:
            from src.jiuwen_nav.tools.mcp_tools import create_mcp_tools
            mcp_tools = await create_mcp_tools(nav_servers)
            for tool in mcp_tools:
                Runner.resource_mgr.add_tool(tool, refresh=True)
                self.agent.ability_manager.add(tool.card)
            logger.info(f"Registered {len(mcp_tools)} nav-category stdio MCP tools "
                        f"(servers: {list(nav_servers.keys())})")
        except Exception as e:
            logger.warning("nav stdio MCP tools registration failed (non-fatal): %s", e)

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


def create_jiuwen_nav_agent(
    config: Optional[ModelConfig] = None,
    session_id: str = "default",
    tool_mode: Optional[str] = None,
) -> JiuwenNavAgent:
    """
    Create a JiuwenNavAgent instance.

    Args:
        config: ModelConfig or None to use default
        session_id: Session ID
        tool_mode: "local" or "mcp_sse". Defaults to config.amap_tool_mode.

    Returns:
        JiuwenNavAgent instance
    """
    return JiuwenNavAgent(config=config, session_id=session_id, tool_mode=tool_mode)