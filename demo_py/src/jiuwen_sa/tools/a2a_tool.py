"""
A2A client tools for jiuwen_sa — allows LLM to call remote nav/pc agents.

Uses a2a-sdk's A2AClient for standard A2A protocol compliance:
- A2ASSECallTool: SSE streaming mode (for nav and pc agents)

NOTE: the python `a2a-sdk` is imported lazily (inside the functions/classes
that actually use it), so merely loading this module — or taking the rust
backend dispatch path through `create_a2a_nav_tool`/`create_a2a_pc_tool` →
`rust_a2a_tool` — does NOT pull a2a-sdk. a2a-sdk is only required under the
python core backend; install it on demand:  pip install .[python-core]
"""

from __future__ import annotations

import asyncio
import logging
from collections.abc import AsyncIterator
from typing import Any, Optional

from src.jiuwen_sa._core import AGENT_CORE_BACKEND, TaskStatus, Tool, ToolCard

logger = logging.getLogger(__name__)


def _use_rust_backend() -> bool:
    """True when jiuwen_sa is on the rust core — route A2A through Rust LfA2aClient."""
    return AGENT_CORE_BACKEND == "rust"

TRANSPORT_PROTOCOL_JSONRPC = "JSONRPC"


def _make_a2a_card(name: str, description: str, url: str) -> A2AAgentCard:
    """Build a protobuf AgentCard with a single JSONRPC interface."""
    from a2a.types import (
        AgentCard as A2AAgentCard,
        AgentCapabilities,
        AgentInterface,
    )

    return A2AAgentCard(
        name=name,
        description=description,
        capabilities=AgentCapabilities(streaming=True, push_notifications=False),
        supported_interfaces=[
            AgentInterface(
                url=url,
                protocol_binding=TRANSPORT_PROTOCOL_JSONRPC,
                protocol_version="1.0",
            )
        ],
        default_input_modes=["text/plain", "application/json"],
        default_output_modes=["text/plain", "application/json"],
        skills=[],
        version="1.0",
    )


class A2ASSECallTool(Tool):
    """A2A tool using SSE streaming mode — yields intermediate events via SendStreamingMessage.

    Suitable for agents with stream_handler (e.g. jiuwen_nav).
    Uses client.stream() to collect all SSE events until task completes.
    """

    DEFAULT_TIMEOUT = 180

    def __init__(self, card: ToolCard, a2a_card: A2AAgentCard, timeout: int = 180):
        super().__init__(card)
        self._a2a_card = a2a_card
        self._timeout = timeout
        self._client: Optional[Any] = None

    async def _get_client(self):
        if self._client is None:
            from a2a.client import ClientConfig, ClientFactory

            config = ClientConfig(streaming=True, polling=False)
            factory = ClientFactory(config)
            self._client = factory.create(self._a2a_card)
        return self._client

    async def invoke(self, inputs: Any, **kwargs) -> str:
        """Call remote agent via SSE streaming, collect all events until completion."""
        if isinstance(inputs, str):
            inputs = {"query": inputs}
        if not isinstance(inputs, dict):
            inputs = {"query": str(inputs)}

        query = inputs.get("query", "")
        if not query:
            return "Error: empty query provided to remote agent"

        conversation_id = inputs.get("conversation_id", "a2a_call")

        from src.jiuwen_sa._core import A2ATransformer
        request_payload = {
            "query": query,
            "conversation_id": conversation_id,
        }
        request = A2ATransformer.to_a2a_request(request_payload)

        try:
            client = await self._get_client()
            # Track the last "final" artifact text (non-chunk artifacts).
            # Stream_handler yields intermediate "chunk" artifacts (token-by-token) and
            # a final "result" artifact. The COMPLETED status event has no artifacts.
            # We keep only the last artifact whose ID does not end with "_chunk".
            last_text = ""

            async with asyncio.timeout(self._timeout):
                async for result in client.send_message(request):
                    agent_result = A2ATransformer.from_a2a_response(result)

                    for artifact in agent_result.artifacts:
                        # Skip intermediate chunks (artifactId contains "chunk")
                        is_chunk = (artifact.artifactId or "").endswith("_chunk")
                        for part in artifact.parts:
                            if part.text and not is_chunk:
                                last_text = part.text

                    if agent_result.status in (TaskStatus.COMPLETED, TaskStatus.FAILED, TaskStatus.CANCELED):
                        # Last chance to grab artifacts from the terminal event
                        for artifact in agent_result.artifacts:
                            for part in artifact.parts:
                                if part.text:
                                    last_text = part.text
                        break

            if last_text:
                logger.info(f"A2A SSE call to {self.card.name} succeeded: {len(last_text)} chars")
                return last_text
            else:
                logger.warning(f"A2A SSE call to {self.card.name} returned no final artifact")
                return "Remote agent completed but returned no text content"

        except asyncio.TimeoutError:
            logger.error(f"A2A SSE call to {self.card.name} timed out after {self._timeout}s")
            self._client = None
            return f"Error: remote agent {self.card.name} timed out"
        except Exception as e:
            logger.error(f"A2A SSE call to {self.card.name} failed: {e}")
            self._client = None
            return f"Error calling remote agent {self.card.name}: {str(e)}"

    async def stream(self, inputs: Any, **kwargs) -> AsyncIterator[str]:
        """Stream intermediate events from remote agent via SSE — yields each chunk."""
        if isinstance(inputs, str):
            inputs = {"query": inputs}
        if not isinstance(inputs, dict):
            inputs = {"query": str(inputs)}

        query = inputs.get("query", "")
        if not query:
            yield "Error: empty query"
            return

        conversation_id = inputs.get("conversation_id", "a2a_call")

        from src.jiuwen_sa._core import A2ATransformer
        request_payload = {
            "query": query,
            "conversation_id": conversation_id,
        }
        request = A2ATransformer.to_a2a_request(request_payload)

        try:
            client = await self._get_client()
            async for result in client.send_message(request):
                agent_result = A2ATransformer.from_a2a_response(result)
                for artifact in agent_result.artifacts:
                    for part in artifact.parts:
                        if part.text:
                            yield part.text

                if agent_result.status in (TaskStatus.COMPLETED, TaskStatus.FAILED, TaskStatus.CANCELED):
                    break

        except Exception as e:
            logger.error(f"A2A SSE stream to {self.card.name} failed: {e}")
            self._client = None
            yield f"Error streaming from {self.card.name}: {str(e)}"

    async def cleanup(self):
        if self._client is not None:
            await self._client.close()
            self._client = None


class A2APollingCallTool(Tool):
    """A2A tool using polling mode — send_message then poll get_task until completion.

    Suitable for agents with only invoke_handler (e.g. jiuwen_pc).
    Uses client.invoke() to submit, then loops client.get_task() to retrieve result.
    """

    DEFAULT_TIMEOUT = 180
    POLL_INTERVAL = 2  # seconds between get_task polls

    def __init__(self, card: ToolCard, a2a_card: A2AAgentCard, timeout: int = 180):
        super().__init__(card)
        self._a2a_card = a2a_card
        self._timeout = timeout
        self._client: Optional[Any] = None

    async def _get_client(self):
        if self._client is None:
            from a2a.client import ClientConfig, ClientFactory

            config = ClientConfig(streaming=False, polling=True)
            factory = ClientFactory(config)
            self._client = factory.create(self._a2a_card)
        return self._client

    async def invoke(self, inputs: Any, **kwargs) -> str:
        """Call remote agent via polling: submit message, then poll get_task until completed."""
        if isinstance(inputs, str):
            inputs = {"query": inputs}
        if not isinstance(inputs, dict):
            inputs = {"query": str(inputs)}

        query = inputs.get("query", "")
        if not query:
            return "Error: empty query provided to remote agent"

        conversation_id = inputs.get("conversation_id", "a2a_call")

        from src.jiuwen_sa._core import A2ATransformer
        request_payload = {
            "query": query,
            "conversation_id": conversation_id,
        }
        request = A2ATransformer.to_a2a_request(request_payload)

        try:
            client = await self._get_client()

            # Step 1: Submit message — send_message returns AsyncIterator[StreamResponse]
            # With polling=True + streaming=False, it sends a non-streaming SendMessage
            # and returns a single StreamResponse with the initial Task
            task_id = None
            async for event in client.send_message(request):
                agent_result = A2ATransformer.from_a2a_response(event)
                task_id = agent_result.task_id

                # Check if task already completed in the initial response
                for artifact in agent_result.artifacts:
                    for part in artifact.parts:
                        if part.text:
                            logger.info(f"A2A polling call to {self.card.name}: got result in initial response")
                            return part.text

                if agent_result.status in (TaskStatus.COMPLETED, TaskStatus.FAILED):
                    break

            if not task_id:
                logger.warning(f"A2A polling call to {self.card.name}: no task_id returned")
                return "Error: remote agent did not return a task ID"

            # Step 2: Poll get_task until completion
            from a2a.types.a2a_pb2 import GetTaskRequest
            elapsed = 0
            while elapsed < self._timeout:
                get_req = GetTaskRequest(id=task_id)
                task = await client.get_task(get_req)

                # Check task state
                state_name = ""
                if hasattr(task.status, 'state'):
                    state_enum = task.status.state
                    try:
                        from a2a.types.a2a_pb2 import TaskState
                        state_name = TaskState.Name(state_enum)
                    except ValueError:
                        state_name = str(state_enum)

                # Collect artifacts from task
                texts = []
                for artifact in task.artifacts:
                    for part in artifact.parts:
                        if part.text:
                            texts.append(part.text)

                if state_name in (
                    "TASK_STATE_COMPLETED",
                    "TASK_STATE_FAILED",
                    "TASK_STATE_CANCELED",
                ):
                    if texts:
                        response = "\n".join(texts)
                        logger.info(f"A2A polling call to {self.card.name} completed: {len(response)} chars, state={state_name}")
                        return response
                    elif state_name == "TASK_STATE_COMPLETED":
                        return "Remote agent completed but returned no text content"
                    else:
                        return f"Remote agent failed: state={state_name}"

                await asyncio.sleep(self.POLL_INTERVAL)
                elapsed += self.POLL_INTERVAL

            logger.error(f"A2A polling call to {self.card.name} timed out after {self._timeout}s")
            return f"Error: remote agent {self.card.name} timed out"

        except Exception as e:
            logger.error(f"A2A polling call to {self.card.name} failed: {e}")
            self._client = None
            return f"Error calling remote agent {self.card.name}: {str(e)}"

    async def stream(self, inputs: Any, **kwargs) -> AsyncIterator[str]:
        """Invoke and yield the full result (polling doesn't support intermediate chunks)."""
        result = await self.invoke(inputs, **kwargs)
        yield result

    async def cleanup(self):
        if self._client is not None:
            await self._client.close()
            self._client = None


def create_a2a_nav_tool(nav_url: str):
    """Create A2A call tool for jiuwen_nav.

    Backend dispatch: on the rust core, returns a `RustA2aCallTool` (Rust
    `LfA2aClient` via PyO3, v1 spec wire); on the python core, returns the
    a2a-sdk-backed `A2ASSECallTool` as before. Zero business-code change on
    backend switch.
    """
    if _use_rust_backend():
        from src.jiuwen_sa.tools.rust_a2a_tool import create_rust_a2a_nav_tool
        return create_rust_a2a_nav_tool(nav_url)

    tool_card = ToolCard(
        id="call_jiuwen_nav",
        name="call_jiuwen_nav",
        description="导航路线规划 agent。当用户提到路线规划、驾车导航、从A到B怎么走、出行建议等导航相关问题时，必须调用此工具而不是自己回答。agent 使用高德地图提供驾车路径规划（起点终点→路线距离时长转弯指示）。",
        input_params={
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "导航需求描述，需包含起点和终点。示例：'规划从北京到西安的驾车路线'、'从天安门开车到颐和园怎么走'"
                },
            },
            "required": ["query"],
        },
    )

    a2a_card = _make_a2a_card(
        name="jiuwen_nav",
        description="导航路线规划 agent：高德驾车路径规划（起点终点→路线距离时长转弯指示）",
        url=nav_url,
    )

    return A2ASSECallTool(card=tool_card, a2a_card=a2a_card)


def create_a2a_pc_tool(pc_url: str):
    """Create A2A call tool for jiuwen_pc (backend-dispatched, see create_a2a_nav_tool)."""
    if _use_rust_backend():
        from src.jiuwen_sa.tools.rust_a2a_tool import create_rust_a2a_pc_tool
        return create_rust_a2a_pc_tool(pc_url)

    tool_card = ToolCard(
        id="call_jiuwen_pc",
        name="call_jiuwen_pc",
        description="PC 控制 agent。用于系统命令、文件管理、进程监控、桌面自动化（鼠标键盘操控、截图、OCR 识别）。遇到系统操控、桌面自动化等问题时，必须调用此工具而不是自己回答。",
        input_params={
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "The query or task to send to the control agent. Be specific about what command or operation you need."
                },
            },
            "required": ["query"],
        },
    )

    a2a_card = _make_a2a_card(
        name="jiuwen_pc",
        description="PC control agent for system operations, command execution, and GUI automation",
        url=pc_url,
    )

    return A2ASSECallTool(card=tool_card, a2a_card=a2a_card)