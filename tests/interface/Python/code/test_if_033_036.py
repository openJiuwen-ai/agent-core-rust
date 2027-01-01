"""Python/PyO3 绑定面 B9 批次：TP-IF-033 ~ TP-IF-036（IF 033~036，共 80 条）。

覆盖 AgentRail / AgentResult+Artifact+Part / McpServerConfig / A2AServer shim
四组接口用例，每条用例对应一个 ``test_<tc_id 小写>`` 函数，并通过
``@pytest.mark.tc`` 保留 tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``free_port`` 夹具与 ``harness.py`` 的 ``loads``；
本文件不修改 conftest/harness/pytest.ini，也不引入三方依赖。

用例 YAML 中属性读取类用例的 ``expected.external`` 存在模板化文案
（形如 ``isinstance(result, X)``），本文件按 ``case_name`` / ``steps.action``
的真实语义断言属性值，不做弱化或折叠；A2AServer 的 ``build_app`` 按契约
抛 ``NotImplementedError``。
"""

from __future__ import annotations

import asyncio
import inspect
import json
import urllib.error
import urllib.request
from types import SimpleNamespace
from typing import Any

import pytest

from harness import loads

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"

# AgentRail 的 10 个 async 钩子（IF-PY-033 契约）。
RAIL_ASYNC_HOOKS = (
    "before_invoke",
    "after_invoke",
    "before_model_call",
    "after_model_call",
    "on_model_exception",
    "before_tool_call",
    "after_tool_call",
    "on_tool_exception",
    "before_task_iteration",
    "after_task_iteration",
)


@pytest.fixture()
def api() -> SimpleNamespace:
    """导入被测 Python 绑定面符号；未构建时 skip。"""
    try:
        from pydantic import ValidationError
        from pydantic_core import PydanticSerializationError

        from openjiuwenrust.core.controller.schema.task import TaskStatus
        from openjiuwenrust.core.foundation.tool.mcp.client.sse_client import (
            McpServerConfig,
        )
        from openjiuwenrust.core.single_agent.rail.base import AgentRail
        from openjiuwenrust.core.single_agent.schema.agent_card import AgentCard
        from openjiuwenrust.core.single_agent.schema.agent_result import (
            AgentResult,
            Artifact,
            Part,
        )
        from openjiuwenrust.extensions.a2a.a2a_server import A2AServer
    except Exception as exc:  # noqa: BLE001 - 未构建时跳过而不是失败
        pytest.skip(f"openjiuwenrust 绑定面不可导入: {exc}")

    return SimpleNamespace(
        ValidationError=ValidationError,
        PydanticSerializationError=PydanticSerializationError,
        TaskStatus=TaskStatus,
        McpServerConfig=McpServerConfig,
        AgentRail=AgentRail,
        AgentCard=AgentCard,
        AgentResult=AgentResult,
        Artifact=Artifact,
        Part=Part,
        A2AServer=A2AServer,
    )


@pytest.fixture()
def agent_card(api: SimpleNamespace) -> Any:
    """构造 A2AServer 用的 AgentCard（id/name/description）。"""
    return api.AgentCard("card-1", "demo", "demo agent")


def _make_invoke_handler():
    """返回一个最小 async invoke_handler（A2A 构造只保存、不调用）。"""

    async def invoke_handler(inputs: Any) -> Any:
        return inputs

    return invoke_handler


def _make_stream_handler():
    """返回一个最小 async iterator stream_handler（A2A 构造只保存、不调用）。"""

    async def stream_handler(inputs: Any):
        if False:  # pragma: no cover - 仅为构成 async generator
            yield None

    return stream_handler


def _card_json(server: Any) -> dict[str, Any]:
    """解析 A2AServer 内部卡片 JSON。"""
    return json.loads(server._card_json)


async def _get_json(port: int, path: str = "/health") -> tuple[int, Any]:
    """异步 GET 并解析 JSON 响应。"""

    def _fetch() -> tuple[int, Any]:
        with urllib.request.urlopen(
            f"http://127.0.0.1:{port}{path}", timeout=1.0
        ) as response:
            return response.status, json.loads(response.read().decode("utf-8"))

    return await asyncio.to_thread(_fetch)


async def _wait_health(port: int, timeout: float = 8.0) -> tuple[int, Any]:
    """轮询等待 /health 就绪，超时抛 AssertionError。"""
    deadline = asyncio.get_running_loop().time() + timeout
    last_error: Exception | None = None
    while asyncio.get_running_loop().time() < deadline:
        try:
            return await _get_json(port, "/health")
        except Exception as exc:  # noqa: BLE001 - 轮询连接
            last_error = exc
            await asyncio.sleep(0.1)
    raise AssertionError(f"A2A server /health 未就绪: {last_error}")


async def _post_jsonrpc(port: int, path: str, payload: dict[str, Any]) -> tuple[int, bytes]:
    """异步 POST JSON-RPC，返回 (status, body)；HTTP 错误码不抛出。"""

    def _post() -> tuple[int, bytes]:
        request = urllib.request.Request(
            f"http://127.0.0.1:{port}{path}",
            data=json.dumps(payload).encode("utf-8"),
            headers={"Content-Type": "application/json"},
        )
        try:
            with urllib.request.urlopen(request, timeout=2.0) as response:
                return response.status, response.read()
        except urllib.error.HTTPError as exc:
            return exc.code, exc.read()

    return await asyncio.to_thread(_post)


# ---------------------------------------------------------------------------
# TP-IF-033 AgentRail（IF-PYBIND-033）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_033_001",
    testpoint_ref="TP-IF-033",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_033_001(api: SimpleNamespace) -> None:
    """PYBIND-033 正常：AgentRail() 可构造。"""
    rail = api.AgentRail()
    assert isinstance(rail, api.AgentRail)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_033_002",
    testpoint_ref="TP-IF-033",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_033_002(api: SimpleNamespace) -> None:
    """PYBIND-033 正常：priority 默认 50。"""
    assert api.AgentRail().priority == 50


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_033_003",
    testpoint_ref="TP-IF-033",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_033_003(api: SimpleNamespace) -> None:
    """PYBIND-033 正常：AgentRail 返回 10 个 async 钩子。"""
    assert len(RAIL_ASYNC_HOOKS) == 10
    found = {
        name
        for name in dir(api.AgentRail)
        if inspect.iscoroutinefunction(getattr(api.AgentRail, name))
    }
    assert found == set(RAIL_ASYNC_HOOKS), f"async hooks 不一致: {found}"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_033_004",
    testpoint_ref="TP-IF-033",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_033_004(api: SimpleNamespace) -> None:
    """PYBIND-033 正常：init/uninit 为 no-op，返回 None。"""
    rail = api.AgentRail()
    assert rail.init(None) is None
    assert rail.uninit(None) is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_033_006",
    testpoint_ref="TP-IF-033",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_033_006(api: SimpleNamespace) -> None:
    """PYBIND-033 正常：async 钩子返回 None。"""
    result = await api.AgentRail().before_invoke(None)
    assert result is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_033_007",
    testpoint_ref="TP-IF-033",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_033_007(api: SimpleNamespace) -> None:
    """PYBIND-033 正常：before_invoke 可调用且默认无副作用。"""
    rail = api.AgentRail()
    assert callable(rail.before_invoke)
    result = await rail.before_invoke(None)
    assert result is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_033_005",
    testpoint_ref="TP-IF-033",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_033_005(
    api: SimpleNamespace, rust: Any
) -> None:
    """PYBIND-033 边界：register_rail 为 no-op，钩子不被回调（D-06 known-gap）。"""

    class CountingRail(api.AgentRail):
        calls = 0

        async def before_invoke(self, ctx: Any) -> None:
            self.calls += 1

    rail = CountingRail()
    agent = rust.ReActAgent(rust.AgentCard("b9-agent-rail", "demo", "demo"))
    await agent.register_rail(rail)
    assert rail.calls == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_033_008",
    testpoint_ref="TP-IF-033",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_033_008(api: SimpleNamespace) -> None:
    """PYBIND-033 边界：子类可覆盖 priority=10。"""

    class PriorityRail(api.AgentRail):
        priority = 10

    rail = PriorityRail()
    assert rail.priority == 10


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_033_009",
    testpoint_ref="TP-IF-033",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_033_009(api: SimpleNamespace) -> None:
    """PYBIND-033 边界：after_invoke 默认 no-op。"""
    result = await api.AgentRail().after_invoke(None)
    assert result is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_033_010",
    testpoint_ref="TP-IF-033",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_033_010(api: SimpleNamespace) -> None:
    """PYBIND-033 边界：子类实例仍是 AgentRail 且 priority 可覆盖为 10。"""

    class PriorityRail(api.AgentRail):
        priority = 10

    result = PriorityRail()
    assert isinstance(result, api.AgentRail)
    assert result.priority == 10


# ---------------------------------------------------------------------------
# TP-IF-034 AgentResult / Artifact / Part（IF-PYBIND-034）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_001",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_001(api: SimpleNamespace) -> None:
    """PYBIND-034 正常：AgentResult 默认 status=None、artifacts=[]。"""
    result = api.AgentResult()
    assert result.status is None
    assert result.artifacts == []


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_002",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_002(api: SimpleNamespace) -> None:
    """PYBIND-034 正常：status 接受 TaskStatus 成员。"""
    result = api.AgentResult(status=api.TaskStatus.COMPLETED)
    assert result.status == api.TaskStatus.COMPLETED


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_003",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_003(api: SimpleNamespace) -> None:
    """PYBIND-034 正常：status 接受匹配字符串并转为成员。"""
    result = api.AgentResult(status="completed")
    assert result.status == api.TaskStatus.COMPLETED


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_005",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_005(api: SimpleNamespace) -> None:
    """PYBIND-034 正常：Artifact 序列化 JSON 含 artifactId 键。"""
    text = api.Artifact(artifactId="a").model_dump_json()
    assert "artifactId" in text
    assert loads(text)["artifactId"] == "a"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_006",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_006(api: SimpleNamespace) -> None:
    """PYBIND-034 正常：Part.raw UTF-8 bytes 序列化为文本。"""
    text = api.Part(raw=b"abc").model_dump_json()
    assert "abc" in text
    assert loads(text)["raw"] == "abc"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_008",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_008(api: SimpleNamespace) -> None:
    """PYBIND-034 正常：AgentResult.model_dump_json 返回 JSON 串。"""
    text = api.AgentResult().model_dump_json()
    assert isinstance(text, str)
    assert isinstance(loads(text), dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_010",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_010(api: SimpleNamespace) -> None:
    """PYBIND-034 正常：AgentResult.task_id 回读。"""
    result = api.AgentResult(task_id="t")
    assert isinstance(result, api.AgentResult)
    assert result.task_id == "t"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_011",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_011(api: SimpleNamespace) -> None:
    """PYBIND-034 正常：AgentResult.artifacts 列表回读。"""
    artifact = api.Artifact()
    result = api.AgentResult(artifacts=[artifact])
    assert isinstance(result, api.AgentResult)
    assert len(result.artifacts) == 1
    assert result.artifacts[0] is artifact


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_012",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_012(api: SimpleNamespace) -> None:
    """PYBIND-034 正常：Artifact name/description 回读。"""
    result = api.Artifact(name="n", description="d")
    assert isinstance(result, api.Artifact)
    assert result.name == "n"
    assert result.description == "d"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_013",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_013(api: SimpleNamespace) -> None:
    """PYBIND-034 正常：Part.text 字段回读。"""
    result = api.Part(text="hi")
    assert isinstance(result, api.Part)
    assert result.text == "hi"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_014",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_014(api: SimpleNamespace) -> None:
    """PYBIND-034 正常：Part.metadata 默认空字典。"""
    result = api.Part()
    assert isinstance(result, api.Part)
    assert result.metadata == {}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_015",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_015(api: SimpleNamespace) -> None:
    """PYBIND-034 正常：AgentResult.metadata 默认空字典。"""
    result = api.AgentResult()
    assert isinstance(result, api.AgentResult)
    assert result.metadata == {}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_004",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_004(api: SimpleNamespace) -> None:
    """PYBIND-034 异常：显式 status=None 抛 ValidationError。"""
    with pytest.raises(api.ValidationError, match="status"):
        api.AgentResult(status=None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_007",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_007(api: SimpleNamespace) -> None:
    """PYBIND-034 异常：raw 非 UTF-8 序列化抛 PydanticSerializationError。"""
    with pytest.raises(api.PydanticSerializationError, match="utf-8"):
        api.Part(raw=b"\xff").model_dump_json()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_016",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_016(api: SimpleNamespace) -> None:
    """PYBIND-034 异常：Artifact.parts 非 list 抛 ValidationError。"""
    with pytest.raises(api.ValidationError, match="parts"):
        api.Artifact(parts="x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_017",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_017(api: SimpleNamespace) -> None:
    """PYBIND-034 异常：非法状态串抛 ValidationError。"""
    with pytest.raises(api.ValidationError, match="status"):
        api.AgentResult(status="nope")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_009",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_009(api: SimpleNamespace) -> None:
    """PYBIND-034 边界：L1 TaskStatus 成员与原始串相等。"""
    assert (api.TaskStatus.COMPLETED == "completed") is True


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_018",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_018(api: SimpleNamespace) -> None:
    """PYBIND-034 边界：Part 全 None 默认。"""
    part = api.Part()
    assert part.text is None
    assert part.raw is None
    assert part.url is None
    assert part.data is None
    assert part.filename is None
    assert part.media_type is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_019",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_019(api: SimpleNamespace) -> None:
    """PYBIND-034 边界：空 bytes 可序列化。"""
    text = api.Part(raw=b"").model_dump_json()
    assert isinstance(text, str)
    assert loads(text)["raw"] == ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_020",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_020(api: SimpleNamespace) -> None:
    """PYBIND-034 边界：Artifact.parts 默认空列表。"""
    result = api.Artifact()
    assert isinstance(result, api.Artifact)
    assert result.parts == []


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_021",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_021(api: SimpleNamespace) -> None:
    """PYBIND-034 边界：status=TaskStatus.UNKNOWN 被接受。"""
    result = api.AgentResult(status=api.TaskStatus.UNKNOWN)
    assert isinstance(result, api.AgentResult)
    assert result.status == api.TaskStatus.UNKNOWN


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_034_022",
    testpoint_ref="TP-IF-034",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_034_022(api: SimpleNamespace) -> None:
    """PYBIND-034 边界：model_dump_json 输出可解析的合法 JSON。"""
    payload = loads(api.AgentResult().model_dump_json())
    assert isinstance(payload, dict)
    assert payload["status"] is None


# ---------------------------------------------------------------------------
# TP-IF-035 McpServerConfig（IF-PYBIND-035）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_001",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_001(api: SimpleNamespace) -> None:
    """PYBIND-035 正常：必填 + 默认构造，client_type 默认 sse。"""
    config = api.McpServerConfig(server_name="n", server_path="p")
    assert config.client_type == "sse"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_004",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_004(api: SimpleNamespace) -> None:
    """PYBIND-035 正常：model_dump 键集合为 7 个字段。"""
    config = api.McpServerConfig(server_name="n", server_path="p")
    assert set(config.model_dump().keys()) == {
        "server_id",
        "server_name",
        "server_path",
        "client_type",
        "params",
        "auth_headers",
        "auth_query_params",
    }


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_005",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_005(api: SimpleNamespace) -> None:
    """PYBIND-035 正常：params dict 回读。"""
    config = api.McpServerConfig(
        server_name="n", server_path="p", params={"command": "x"}
    )
    assert config.params["command"] == "x"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_009",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_009(api: SimpleNamespace) -> None:
    """PYBIND-035 正常：server_name 回读。"""
    config = api.McpServerConfig(server_name="n", server_path="p")
    assert config.server_name == "n"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_010",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_010(api: SimpleNamespace) -> None:
    """PYBIND-035 正常：server_path 回读。"""
    config = api.McpServerConfig(server_name="n", server_path="p")
    assert config.server_path == "p"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_011",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_011(api: SimpleNamespace) -> None:
    """PYBIND-035 正常：显式 server_id 回读。"""
    config = api.McpServerConfig(server_name="n", server_path="p", server_id="s1")
    assert config.server_id == "s1"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_012",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_012(api: SimpleNamespace) -> None:
    """PYBIND-035 正常：显式 client_type=stdio 回读。"""
    config = api.McpServerConfig(
        server_name="n", server_path="p", client_type="stdio"
    )
    assert config.client_type == "stdio"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_013",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_013(api: SimpleNamespace) -> None:
    """PYBIND-035 正常：auth_headers dict 回读。"""
    config = api.McpServerConfig(
        server_name="n", server_path="p", auth_headers={"X": "1"}
    )
    assert config.auth_headers == {"X": "1"}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_014",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_014(api: SimpleNamespace) -> None:
    """PYBIND-035 正常：auth_query_params dict 回读。"""
    config = api.McpServerConfig(
        server_name="n", server_path="p", auth_query_params={"k": "v"}
    )
    assert config.auth_query_params == {"k": "v"}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_015",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_015(api: SimpleNamespace) -> None:
    """PYBIND-035 正常：model_dump 中 server_name 值正确。"""
    config = api.McpServerConfig(server_name="n", server_path="p")
    assert config.model_dump()["server_name"] == "n"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_002",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_002(api: SimpleNamespace) -> None:
    """PYBIND-035 异常：缺 server_name 抛 ValidationError。"""
    with pytest.raises(api.ValidationError, match="server_name"):
        api.McpServerConfig(server_path="p")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_003",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_003(api: SimpleNamespace) -> None:
    """PYBIND-035 异常：缺 server_path 抛 ValidationError。"""
    with pytest.raises(api.ValidationError, match="server_path"):
        api.McpServerConfig(server_name="n")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_008",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_008(api: SimpleNamespace) -> None:
    """PYBIND-035 异常：params 非 dict 抛 ValidationError。"""
    with pytest.raises(api.ValidationError, match="params"):
        api.McpServerConfig(server_name="n", server_path="p", params=[])


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_016",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_016(api: SimpleNamespace) -> None:
    """PYBIND-035 异常：server_name=int 抛 ValidationError。"""
    with pytest.raises(api.ValidationError, match="server_name"):
        api.McpServerConfig(server_name=1, server_path="p")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_006",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_006(api: SimpleNamespace) -> None:
    """PYBIND-035 边界：默认 server_id 为 uuid4 hex（32 位）。"""
    server_id = api.McpServerConfig(server_name="n", server_path="p").server_id
    assert len(server_id) == 32
    int(server_id, 16)  # 全部为十六进制字符，否则 ValueError


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_007",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_007(api: SimpleNamespace) -> None:
    """PYBIND-035 边界：auth_query_params 默认空字典。"""
    config = api.McpServerConfig(server_name="n", server_path="p")
    assert config.auth_query_params == {}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_017",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_017(api: SimpleNamespace) -> None:
    """PYBIND-035 边界：params 默认空字典。"""
    config = api.McpServerConfig(server_name="n", server_path="p")
    assert config.params == {}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_035_018",
    testpoint_ref="TP-IF-035",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_035_018(api: SimpleNamespace) -> None:
    """PYBIND-035 边界：client_type=streamable_http 接受。"""
    config = api.McpServerConfig(
        server_name="n", server_path="p", client_type="streamable_http"
    )
    assert config.client_type == "streamable_http"


# ---------------------------------------------------------------------------
# TP-IF-036 A2AServer shim（IF-PYBIND-036）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_001",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_001(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 正常：A2AServer 默认参数可构造。"""
    server = api.A2AServer(
        agent_card=agent_card, invoke_handler=_make_invoke_handler()
    )
    assert isinstance(server, api.A2AServer)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_007",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_036_007(
    api: SimpleNamespace, agent_card: Any, free_port: int
) -> None:
    """PYBIND-036 正常：默认 core_backend 经 /health 暴露为 rust。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        interface_url=f"http://127.0.0.1:{free_port}/a2a/jsonrpc/",
    )
    try:
        await server.start(host="127.0.0.1", port=free_port)
        status, payload = await _wait_health(free_port)
        assert status == 200
        assert payload["core_backend"] == "rust"
    finally:
        await server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_008",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_036_008(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 正常：await start(host, port=0) 返回 None。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        interface_url="http://127.0.0.1:1/a2a/jsonrpc/",
    )
    try:
        result = await server.start(host="127.0.0.1", port=0)
        assert result is None
    finally:
        await server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_009",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_036_009(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 正常：await stop() 返回 None。"""
    server = api.A2AServer(
        agent_card=agent_card, invoke_handler=_make_invoke_handler()
    )
    result = await server.stop()
    assert result is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_011",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_011(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 正常：stream_handler 构造成功。"""
    server = api.A2AServer(
        agent_card=agent_card, stream_handler=_make_stream_handler()
    )
    assert isinstance(server, api.A2AServer)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_012",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_012(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 正常：卡片 JSON 含 name。"""
    server = api.A2AServer(
        agent_card=agent_card, invoke_handler=_make_invoke_handler()
    )
    assert _card_json(server)["name"] == "demo"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_013",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_013(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 正常：卡片含 supportedInterfaces。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        interface_url="http://x/a2a/jsonrpc/",
    )
    interfaces = _card_json(server)["supportedInterfaces"]
    assert interfaces[0]["url"] == "http://x/a2a/jsonrpc/"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_014",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_014(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 正常：adapter_id 默认为 openjiuwen-a2a-agent。"""
    server = api.A2AServer(
        agent_card=agent_card, invoke_handler=_make_invoke_handler()
    )
    assert server.adapter_id == "openjiuwen-a2a-agent"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_015",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_015(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 正常：显式 core_backend=python 被保存。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        core_backend="python",
    )
    assert server._core_backend == "python"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_016",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_036_016(
    api: SimpleNamespace, agent_card: Any, free_port: int
) -> None:
    """PYBIND-036 正常：start(host, port) 返回 None。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        interface_url=f"http://127.0.0.1:{free_port}/a2a/jsonrpc/",
    )
    try:
        result = await server.start(host="127.0.0.1", port=free_port)
        assert result is None
    finally:
        await server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_017",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_036_017(
    api: SimpleNamespace, agent_card: Any, free_port: int
) -> None:
    """PYBIND-036 正常：stop 后可再次 start。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        interface_url=f"http://127.0.0.1:{free_port}/a2a/jsonrpc/",
    )
    try:
        await server.start(host="127.0.0.1", port=free_port)
        await server.stop()
        result = await server.start(host="127.0.0.1", port=free_port)
        assert result is None
        assert server._server is not None
    finally:
        await server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_018",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_018(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 正常：interface_url 接受并进入卡片 supportedInterfaces。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        interface_url="http://x",
    )
    assert _card_json(server)["supportedInterfaces"][0]["url"] == "http://x"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_019",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_019(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 正常：小写 protocol_binding=jsonrpc 接受。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        protocol_binding="jsonrpc",
    )
    assert isinstance(server, api.A2AServer)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_020",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_020(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 正常：invoke_handler 被保存。"""
    handler = _make_invoke_handler()
    server = api.A2AServer(agent_card=agent_card, invoke_handler=handler)
    assert server._invoke_handler is handler


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_021",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_021(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 正常：stream_handler 被保存。"""
    handler = _make_stream_handler()
    server = api.A2AServer(agent_card=agent_card, stream_handler=handler)
    assert server._stream_handler is handler


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_002",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_002(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 异常：protocol_binding 非 JSONRPC 抛 ValueError。"""
    with pytest.raises(ValueError, match="JSONRPC"):
        api.A2AServer(
            agent_card=agent_card,
            protocol_binding="REST",
            invoke_handler=_make_invoke_handler(),
        )


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_003",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_003(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 异常：无 handler 抛 ValueError。"""
    with pytest.raises(ValueError, match="handler"):
        api.A2AServer(agent_card=agent_card)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_004",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_004(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 异常：build_app 未实现，抛 NotImplementedError。"""
    server = api.A2AServer(
        agent_card=agent_card, invoke_handler=_make_invoke_handler()
    )
    with pytest.raises(NotImplementedError, match="FastAPI"):
        server.build_app()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_022",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_022(api: SimpleNamespace) -> None:
    """PYBIND-036 异常：agent_card=None 抛 ValueError。"""
    with pytest.raises(ValueError, match="agent_card"):
        api.A2AServer(agent_card=None, invoke_handler=_make_invoke_handler())


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_023",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_023(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 异常：protocol_binding 空串抛 ValueError。"""
    with pytest.raises(ValueError, match="JSONRPC"):
        api.A2AServer(
            agent_card=agent_card,
            protocol_binding="",
            invoke_handler=_make_invoke_handler(),
        )


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_024",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_036_024(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 异常：start 端口越界抛 RuntimeError。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        interface_url="http://127.0.0.1:70000/a2a/jsonrpc/",
    )
    try:
        with pytest.raises(RuntimeError, match="port"):
            await server.start(port=70000)
    finally:
        await server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_005",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_036_005(
    api: SimpleNamespace, agent_card: Any, free_port: int
) -> None:
    """PYBIND-036 边界：自定义 rpc_url 未生效，默认路由仍服务（D-30 known-gap）。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        interface_url=f"http://127.0.0.1:{free_port}/a2a/jsonrpc/",
        rpc_url="/custom",
    )
    payload = {"jsonrpc": "2.0", "id": 1, "method": "nope"}
    try:
        await server.start(host="127.0.0.1", port=free_port)
        await _wait_health(free_port)
        default_status, default_body = await _post_jsonrpc(
            free_port, "/a2a/jsonrpc/", payload
        )
        assert default_status == 200
        assert json.loads(default_body)["error"]["code"] == -32601
        custom_status, _ = await _post_jsonrpc(free_port, "/custom", payload)
        assert custom_status == 404
    finally:
        await server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_006",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_036_006(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 边界：卡片 protocolBinding 固定为 JSONRPC（D-34 known-gap）。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        interface_url="http://x/a2a/jsonrpc/",
    )
    interfaces = _card_json(server)["supportedInterfaces"]
    assert interfaces[0]["protocolBinding"] == "JSONRPC"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_010",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_036_010(
    api: SimpleNamespace, agent_card: Any, free_port: int
) -> None:
    """PYBIND-036 边界：log_level 未使用，start 仍正常（D-30 known-gap）。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        interface_url=f"http://127.0.0.1:{free_port}/a2a/jsonrpc/",
    )
    try:
        result = await server.start(
            host="127.0.0.1", port=free_port, log_level="debug"
        )
        assert result is None
        assert server._server is not None
    finally:
        await server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_025",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_025(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 边界：adapter_id 默认值。"""
    server = api.A2AServer(
        agent_card=agent_card, invoke_handler=_make_invoke_handler()
    )
    assert server.adapter_id == "openjiuwen-a2a-agent"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_026",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_026(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 边界：rpc_url 默认 /a2a/jsonrpc/。"""
    server = api.A2AServer(
        agent_card=agent_card, invoke_handler=_make_invoke_handler()
    )
    assert server._rpc_url == "/a2a/jsonrpc/"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_027",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_027(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 边界：rest_url 默认 /a2a/rest。"""
    default_rest_url = inspect.signature(
        api.A2AServer.__init__
    ).parameters["rest_url"].default
    assert default_rest_url == "/a2a/rest"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_028",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_036_028(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 边界：core_backend 默认 rust。"""
    server = api.A2AServer(
        agent_card=agent_card, invoke_handler=_make_invoke_handler()
    )
    assert server._core_backend == "rust"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_029",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_036_029(
    api: SimpleNamespace, agent_card: Any, free_port: int
) -> None:
    """PYBIND-036 边界：log_level='debug' 被接受。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        interface_url=f"http://127.0.0.1:{free_port}/a2a/jsonrpc/",
    )
    try:
        result = await server.start(
            host="127.0.0.1", port=free_port, log_level="debug"
        )
        assert result is None
    finally:
        await server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_036_030",
    testpoint_ref="TP-IF-036",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_036_030(
    api: SimpleNamespace, agent_card: Any
) -> None:
    """PYBIND-036 边界：start 使用默认 host/port。"""
    server = api.A2AServer(
        agent_card=agent_card,
        invoke_handler=_make_invoke_handler(),
        interface_url="http://127.0.0.1:8000/a2a/jsonrpc/",
    )
    try:
        result = await server.start()
        assert result is None
        assert server._server is not None
    finally:
        await server.stop()
