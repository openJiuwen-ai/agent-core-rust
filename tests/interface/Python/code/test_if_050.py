"""Python/PyO3 绑定面 S20 批次：TP-IF-050（组合/唯一性/字符串补充，20 条）。

覆盖四类补充用例：
- 组合：ModelClientConfig / ModelRequestConfig / ReActAgentConfig / McpServerConfig /
  A2aClient / AgentResult / SysOperationCard / A2aServer / RunnerConfig 全字段组合；
- 字符串：中文、emoji、引号、换行、转义字符原样回读；
- 唯一性：A2aServer 同 messageId 两次 SendMessage（known-gap）；
- 序列化：A2aClient 重复 JSON 键（serde 后者生效）。

每条用例对应一个 ``test_<tc_id 小写>`` 函数，并通过 ``@pytest.mark.tc``
保留 tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``rust`` / ``free_port`` / ``a2a_server`` 夹具；
回显 query 的 A2aServer 夹具在本文件内定义。本文件不修改 conftest/harness/
pytest.ini，也不引入三方依赖。

A2aClient 的同步方法内部在 tokio 运行时上 block_on，统一放到工作线程执行，
避免阻塞承载服务端 handler 的 Python 事件循环。
"""

from __future__ import annotations

import asyncio
import json
import urllib.request
from types import SimpleNamespace
from typing import Any

import pytest
import pytest_asyncio

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"


# ---------------------------------------------------------------------------
# 公共辅助
# ---------------------------------------------------------------------------


def _post(
    url: str, body: dict[str, Any], timeout: float = 15.0
) -> tuple[int, bytes]:
    """向 A2A JSON-RPC 端点发送 POST，返回 (status, body)。"""
    request = urllib.request.Request(
        url,
        data=json.dumps(body).encode("utf-8"),
        headers={"Content-Type": "application/json", "Accept": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return response.status, response.read()


def _health_get(url: str, timeout: float = 1.0) -> bytes:
    """读取 A2aServer 的 /health 探针端点。"""
    with urllib.request.urlopen(url, timeout=timeout) as response:
        return response.read()


async def _wait_health(base_url: str, timeout: float = 8.0) -> None:
    """轮询 /health 直到服务就绪，超时则断言失败。"""
    deadline = asyncio.get_running_loop().time() + timeout
    last_error: Exception | None = None
    while asyncio.get_running_loop().time() < deadline:
        try:
            await asyncio.to_thread(_health_get, f"{base_url}/health", 0.5)
            return
        except Exception as exc:  # noqa: BLE001 - 轮询连接
            last_error = exc
            await asyncio.sleep(0.1)
    raise AssertionError(f"A2A server not ready at {base_url}: {last_error}")


def _card_json(port: int, name: str = "echo") -> str:
    """构造 A2aServer 可解析的 Agent Card JSON（含 supportedInterfaces）。"""
    return json.dumps(
        {
            "name": name,
            "description": "echo agent",
            "supportedInterfaces": [
                {
                    "url": f"http://127.0.0.1:{port}/a2a/jsonrpc/",
                    "protocolBinding": "JSONRPC",
                }
            ],
        }
    )


@pytest_asyncio.fixture()
async def echo_a2a_server(free_port: int):
    """启动一个把 query 原样回显为终端文本的 A2aServer；退出时必定 stop。"""
    from openjiuwenrust._rust import A2aServer
    from openjiuwenrust.core.controller.schema.task import TaskStatus
    from openjiuwenrust.core.single_agent.schema.agent_result import (
        AgentResult,
        Artifact,
        Part,
    )

    async def invoke_handler(inputs: dict[str, Any]) -> Any:
        return AgentResult(
            status=TaskStatus.COMPLETED,
            artifacts=[
                Artifact(
                    artifactId="echo",
                    parts=[Part(text=inputs.get("query", ""))],
                )
            ],
        )

    server = A2aServer(
        _card_json(free_port),
        json.dumps({"host": "127.0.0.1", "port": free_port}),
        invoke_handler=invoke_handler,
        core_backend="rust",
    )
    server.start(asyncio.get_running_loop())
    base_url = f"http://127.0.0.1:{free_port}"
    try:
        await _wait_health(base_url)
        yield SimpleNamespace(base_url=base_url, server=server)
    finally:
        server.stop()


# ---------------------------------------------------------------------------
# 组合类：050_001 ~ 050_009
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_001",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_001(rust: Any) -> None:
    """PYBIND-050 正常：ModelClientConfig 全字段组合后 getter 回读。"""
    cfg = rust.ModelClientConfig("OpenAI", "k", "https://x", True, {"X": "1"})
    assert cfg.client_provider == "OpenAI"
    assert cfg.api_key == "k"
    assert cfg.api_base == "https://x"
    assert cfg.verify_ssl is True


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_002",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_002(rust: Any) -> None:
    """PYBIND-050 正常：ModelRequestConfig 全字段组合后 getter 回读。"""
    cfg = rust.ModelRequestConfig(
        "m", temperature=0.5, top_p=0.2, max_tokens=100
    )
    assert cfg.model == "m"
    assert cfg.temperature == 0.5
    assert cfg.top_p == 0.2


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_003",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_003(rust: Any) -> None:
    """PYBIND-050 正常：ReActAgentConfig 链式配置后三项关键字段回读。"""
    cfg = rust.ReActAgentConfig()
    cfg.configure_model_client("OpenAI", "k", "https://x", "m", False)
    cfg.configure_max_iterations(3)
    cfg.configure_prompt_template([{}])
    cfg.workspace = {"root": "/tmp"}
    cfg.sys_operation_id = "op"
    assert cfg.max_iterations == 3
    assert cfg.model_name == "m"
    assert cfg.sys_operation_id == "op"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_004",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_004() -> None:
    """PYBIND-050 正常：McpServerConfig 全字段组合后 model_dump 校验。"""
    from openjiuwenrust.core.foundation.tool.mcp.client.sse_client import (
        McpServerConfig,
    )

    config = McpServerConfig(
        server_id="sid",
        server_name="s",
        server_path="/x",
        client_type="stdio",
        params={"command": "x"},
        auth_headers={"X": "1"},
        auth_query_params={"q": "v"},
    )
    dumped = config.model_dump()
    assert dumped["server_id"] == "sid"
    assert dumped["client_type"] == "stdio"
    assert dumped["auth_headers"] == {"X": "1"}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_005",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_005(rust: Any) -> None:
    """PYBIND-050 正常：A2aClient 全字段配置可构造且 endpoint 回读。

    streaming / verify_ssl 无公开 getter，至少校验 endpoint 与实例类型。
    """
    client = rust.A2aClient(
        json.dumps(
            {
                "endpoint": "http://127.0.0.1:1/a2a/jsonrpc/",
                "streaming": True,
                "verify_ssl": True,
                "card": {"name": "c"},
                "auth_headers": {"X": "1"},
            }
        )
    )
    assert isinstance(client, rust.A2aClient)
    assert client.endpoint == "http://127.0.0.1:1/a2a/jsonrpc/"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_006",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_006() -> None:
    """PYBIND-050 正常：AgentResult 全字段组合后 task_id/artifacts/parts 校验。"""
    from openjiuwenrust.core.controller.schema.task import TaskStatus
    from openjiuwenrust.core.single_agent.schema.agent_result import (
        AgentResult,
        Artifact,
        Part,
    )

    result = AgentResult(
        task_id="t",
        sessionId="s",
        status=TaskStatus.COMPLETED,
        artifacts=[
            Artifact(
                artifactId="a",
                parts=[
                    Part(text="x"),
                    Part(raw=b"y"),
                    Part(url="https://x"),
                    Part(data={"k": 1}),
                ],
            )
        ],
        metadata={"m": 1},
    )
    assert result.task_id == "t"
    assert len(result.artifacts) == 1
    assert len(result.artifacts[0].parts) == 4


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_007",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_007(rust: Any) -> None:
    """PYBIND-050 正常：SysOperationCard 全字段组合，注册后回读 mode/id。"""
    card = rust.SysOperationCard(
        rust.OperationMode.LOCAL, rust.LocalWorkConfig(work_dir=".")
    )
    assert rust.Runner.resource_mgr.add_sys_operation(card) == (
        f"registered_sysop_{card.id}"
    )
    operation = rust.Runner.resource_mgr.get_sys_operation(card.id)
    assert operation is not None
    assert operation.mode == rust.OperationMode.LOCAL


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_008",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_008(rust: Any, free_port: int) -> None:
    """PYBIND-050 正常：A2aServer 全字段构造，未启动时 is_running 为 False。"""

    async def invoke_handler(inputs: dict[str, Any]) -> Any:
        return inputs

    async def stream_handler(inputs: dict[str, Any]):
        if False:  # pragma: no cover - 仅为构成 async generator
            yield None

    server = rust.A2aServer(
        _card_json(free_port),
        json.dumps({"host": "127.0.0.1", "port": free_port}),
        invoke_handler=invoke_handler,
        stream_handler=stream_handler,
        core_backend="rust",
    )
    assert isinstance(server, rust.A2aServer)
    assert server.is_running is False
    assert f"127.0.0.1:{free_port}" in repr(server)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_009",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_009(rust: Any) -> None:
    """PYBIND-050 正常：RunnerConfig 全字段组合后回读。"""
    config = rust.RunnerConfig(
        distributed_mode=False,
        checkpointer_config=rust.CheckpointerConfig(type_="in_memory", conf={}),
    )
    assert config.distributed_mode is False
    assert config.checkpointer_config is not None


# ---------------------------------------------------------------------------
# 字符串类：050_010 ~ 050_017
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_010",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_010(rust: Any) -> None:
    """PYBIND-050 正常：BaseCard.name 中文+emoji 原样回读。"""
    card = rust.BaseCard(name="中文😀", description="desc")
    assert card.name == "中文😀"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_011",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_011(rust: Any) -> None:
    """PYBIND-050 正常：BaseCard.description 含引号原样回读。"""
    card = rust.BaseCard(description='中文 "引号" 反斜杠')
    assert card.description == '中文 "引号" 反斜杠'


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_012",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_012(rust: Any) -> None:
    """PYBIND-050 正常：AgentCard 中文名/描述原样回读。"""
    card = rust.AgentCard("a", name="中文名", description="中文描述")
    assert card.name == "中文名"
    assert card.description == "中文描述"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_013",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_013(rust: Any) -> None:
    """PYBIND-050 正常：ToolCard 中文名与含换行描述原样回读。"""
    card = rust.ToolCard("t", "中文名", "中文\n描述")
    assert card.name == "中文名"
    assert "\n" in card.description


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_014",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_014(rust: Any) -> None:
    """PYBIND-050 正常：UserMessage 引号/反斜杠/换行原样回读。"""
    content = 'a"b\\c\nd'
    message = rust.UserMessage(content=content)
    assert message.content == content


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_015",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_015(rust: Any) -> None:
    """PYBIND-050 正常：AssistantMessage 中文+emoji 原样回读。"""
    message = rust.AssistantMessage(content="中文😀")
    assert message.content == "中文😀"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_016",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_016() -> None:
    """PYBIND-050 正常：McpServerConfig.server_name 中文原样回读。"""
    from openjiuwenrust.core.foundation.tool.mcp.client.sse_client import (
        McpServerConfig,
    )

    config = McpServerConfig(server_name="中文服务", server_path="/x")
    assert config.server_name == "中文服务"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_017",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_017() -> None:
    """PYBIND-050 正常：Part.text 中文+emoji 原样回读。"""
    from openjiuwenrust.core.single_agent.schema.agent_result import Part

    part = Part(text="中文😀")
    assert part.text == "中文😀"


# ---------------------------------------------------------------------------
# 唯一性/序列化：050_018 ~ 050_020
# ---------------------------------------------------------------------------


@pytest.mark.known_gap
@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_018",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_050_018(a2a_server: Any) -> None:
    """PYBIND-050 known-gap：同 messageId 两次 SendMessage 均 200 且 task_id 不同。

    契约未声明 messageId 唯一性，本用例记录当前行为：服务端每次请求生成新 task。
    """
    endpoint = f"{a2a_server.base_url}/a2a/jsonrpc/"

    def _body(request_id: str) -> dict[str, Any]:
        return {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "SendMessage",
            "params": {
                "message": {
                    "messageId": "dup-message-id",
                    "role": "ROLE_USER",
                    "parts": [{"text": "hi"}],
                }
            },
        }

    status1, raw1 = await asyncio.to_thread(_post, endpoint, _body("1"))
    status2, raw2 = await asyncio.to_thread(_post, endpoint, _body("2"))
    assert status1 == 200
    assert status2 == 200
    task_id1 = json.loads(raw1)["result"]["task"]["id"]
    task_id2 = json.loads(raw2)["result"]["task"]["id"]
    assert task_id1 != task_id2


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_019",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_050_019(
    rust: Any, echo_a2a_server: Any
) -> None:
    """PYBIND-050 边界：A2aClient 收到重复 query 键时后者生效。"""
    client = rust.A2aClient(
        json.dumps(
            {"endpoint": f"{echo_a2a_server.base_url}/a2a/jsonrpc/"}
        )
    )
    result = await asyncio.to_thread(
        client.send_message, '{"query":"first","query":"second"}'
    )
    assert result == "second"


@pytest.mark.known_gap
@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_050_020",
    testpoint_ref="TP-IF-050",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_050_020(rust: Any) -> None:
    """PYBIND-050 known-gap：AbilityManager 重复添加同 ToolCard 均返回 added_ 前缀。

    ToolCard.id 唯一性契约未声明，本用例记录当前行为：两次均成功返回。
    """
    agent = rust.ReActAgent(rust.AgentCard("dup-tool-agent"))
    first = agent.ability_manager.add(rust.ToolCard("dup-tool", "dup-tool", "d"))
    second = agent.ability_manager.add(rust.ToolCard("dup-tool", "dup-tool", "d"))
    assert first == "added_dup-tool"
    assert second == "added_dup-tool"
