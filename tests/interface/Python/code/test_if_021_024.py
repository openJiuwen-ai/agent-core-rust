"""Python/PyO3 绑定面 B6 批次：TP-IF-021 ~ TP-IF-024（IF 021~024，共 116 条）。

覆盖 AbilityManager / CallbackTool / McpClient / A2aClient 四组接口用例，
每条用例对应一个 ``test_<tc_id 小写>`` 函数，并通过 ``@pytest.mark.tc``
保留 tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``rust`` / ``a2a_server`` 夹具、``harness.py``
的 ``loads`` 与根目录 ``mcp_stdio_stub.py``；本文件不修改共享文件，也不引入
三方依赖。

A2A 的同步客户端方法（send_message/get_task/destroy）内部在 tokio 运行时
上 block_on，需放到工作线程执行，避免阻塞 Python 事件循环导致服务端 handler
无法被调度（统一用 ``asyncio.to_thread``）。

blocked 说明：
- 021_005：公开 Python 面无法构造“agent 缺失”的 AbilityManager。
- 024_015：E2 ``transport_destroy_count == 1`` 无公开 getter，无法注入局部
  计数；E1（两次 destroy 均返回 None）已真实断言后显式 skip。
"""

from __future__ import annotations

import asyncio
import json
import sys
import urllib.request
from pathlib import Path
from typing import Any

import pytest

from harness import loads

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"

# tests/if/fea-pybindsurface/test_if_021_024.py -> tests/mcp_stdio_stub.py
MCP_STUB = Path(__file__).resolve().parent / "mcp_stdio_stub.py"

# 仅用于构造类用例（不做任何网络调用）的合法 endpoint。
A2A_ENDPOINT = "http://127.0.0.1:1/a2a/jsonrpc/"
# 用于“服务不可达”类用例的确定不可达 endpoint。
A2A_UNREACHABLE = "http://127.0.0.1:9/a2a/jsonrpc/"
MCP_UNREACHABLE = "http://127.0.0.1:9/mcp"


# ---------------------------------------------------------------------------
# 公共辅助
# ---------------------------------------------------------------------------


def _new_ability_manager(rust: Any, agent_id: str) -> Any:
    """为用例构造独一无二的 ReActAgent，并返回其 AbilityManager。"""
    return rust.ReActAgent(rust.AgentCard(agent_id)).ability_manager


def _mcp_config(**overrides: Any) -> str:
    """构造指向本地 stdio stub 的 McpServerConfig JSON。"""
    base: dict[str, Any] = {
        "server_id": "s1",
        "server_name": "n",
        "server_path": str(MCP_STUB),
        "client_type": "stdio",
        "params": {"command": sys.executable, "args": [str(MCP_STUB)]},
    }
    base.update(overrides)
    return json.dumps(base)


def _mcp_http_config(client_type: str) -> str:
    """构造指向不可达 HTTP 地址的 McpServerConfig JSON（不连接）。"""
    return json.dumps(
        {
            "server_id": "s1",
            "server_name": "n",
            "server_path": MCP_UNREACHABLE,
            "client_type": client_type,
            "params": {"url": MCP_UNREACHABLE},
        }
    )


def _a2a_config(**overrides: Any) -> str:
    """构造 A2aClientConfig JSON，默认指向仅用于构造的合法 endpoint。"""
    base: dict[str, Any] = {"endpoint": A2A_ENDPOINT}
    base.update(overrides)
    return json.dumps(base)


def _server_endpoint(a2a_server: Any) -> str:
    return f"{a2a_server.base_url}/a2a/jsonrpc/"


def _create_task(a2a_server: Any) -> str:
    """通过 SendMessage 创建任务并返回 task id（供 get_task 成功路径使用）。"""
    body = {
        "jsonrpc": "2.0",
        "id": "create-task",
        "method": "SendMessage",
        "params": {
            "message": {
                "messageId": "m1",
                "role": "ROLE_USER",
                "parts": [{"text": "ping"}],
            }
        },
    }
    request = urllib.request.Request(
        _server_endpoint(a2a_server),
        data=json.dumps(body).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(request, timeout=5.0) as response:
        payload = json.loads(response.read().decode("utf-8"))
    return payload["result"]["task"]["id"]


@pytest.fixture()
def mcp_client(rust: Any):
    """构造并连接 stdio stub 的 McpClient；用例结束后断开。"""
    client = rust.McpClient(_mcp_config())
    assert client.connect(0, 10.0) is True
    try:
        yield client
    finally:
        client.disconnect(5.0)


# ---------------------------------------------------------------------------
# TP-IF-021 AbilityManager（IF-PYBIND-021）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_001",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_001(rust: Any) -> None:
    """PYBIND-021 正常：add(ToolCard) 返回 added_ 前缀。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_001")
    result = manager.add(rust.ToolCard("t", "n", "d"))
    assert result.startswith("added_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_002",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_002(rust: Any) -> None:
    """PYBIND-021 正常：add_callback_tool 返回 added_callback_ 前缀。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_002")
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    result = manager.add_callback_tool(tool)
    assert result.startswith("added_callback_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_007",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_007(rust: Any) -> None:
    """PYBIND-021 正常：add 返回 str 且带 added_ 前缀。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_007")
    result = manager.add(rust.ToolCard("t", "n", "d"))
    assert isinstance(result, str)
    assert result.startswith("added_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_008",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_008(rust: Any) -> None:
    """PYBIND-021 正常：add 返回值含卡片 name。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_008")
    result = manager.add(rust.ToolCard("t", "named", "d"))
    assert result.startswith("added_")
    assert "named" in result


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_009",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_009(rust: Any) -> None:
    """PYBIND-021 正常：add_callback_tool 返回 str 且带 added_callback_ 前缀。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_009")
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    result = manager.add_callback_tool(tool)
    assert isinstance(result, str)
    assert result.startswith("added_callback_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_010",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_010(rust: Any) -> None:
    """PYBIND-021 正常：add_callback_tool 返回值含卡片 name。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_010")
    tool = rust.CallbackTool(rust.ToolCard("t", "named", "d"), lambda inputs: inputs)
    result = manager.add_callback_tool(tool)
    assert result.startswith("added_callback_")
    assert "named" in result


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_011",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_011(rust: Any) -> None:
    """PYBIND-021 正常：连续 add 两个卡片均返回 added_ 前缀。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_011")
    first = manager.add(rust.ToolCard("t1", "n1", "d"))
    second = manager.add(rust.ToolCard("t2", "n2", "d"))
    assert first.startswith("added_")
    assert second.startswith("added_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_012",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_012(rust: Any) -> None:
    """PYBIND-021 正常：agent.ability_manager 可直接 add。"""
    agent = rust.ReActAgent(rust.AgentCard("TC_IF_PYBIND_SURFACE_021_012"))
    result = agent.ability_manager.add(rust.ToolCard("t", "n", "d"))
    assert result.startswith("added_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_003",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_003(rust: Any) -> None:
    """PYBIND-021 异常：add 非 ToolCard 抛 TypeError（含 card）。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_003")
    with pytest.raises(TypeError, match="card"):
        manager.add("x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_004",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_004(rust: Any) -> None:
    """PYBIND-021 异常：add_callback_tool 非 CallbackTool 抛 TypeError（含 py_tool）。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_004")
    with pytest.raises(TypeError, match="py_tool"):
        manager.add_callback_tool("x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_005",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_005(rust: Any) -> None:
    """PYBIND-021 异常：agent 缺失时抛 RuntimeError。"""
    agent_id = "TC_IF_PYBIND_SURFACE_021_005"
    manager = _new_ability_manager(rust, agent_id)
    assert rust._test_remove_agent(agent_id) is True
    with pytest.raises(RuntimeError, match="agent not found"):
        manager.add(rust.ToolCard("t", "t", "d"))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_013",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_013(rust: Any) -> None:
    """PYBIND-021 异常：add(None) 抛 TypeError（含 card）。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_013")
    with pytest.raises(TypeError, match="card"):
        manager.add(None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_014",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_014(rust: Any) -> None:
    """PYBIND-021 异常：add_callback_tool(None) 抛 TypeError（含 py_tool）。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_014")
    with pytest.raises(TypeError, match="py_tool"):
        manager.add_callback_tool(None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_016",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_016(rust: Any) -> None:
    """PYBIND-021 异常：add 收到 CallbackTool 抛 TypeError（含 card）。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_016")
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    with pytest.raises(TypeError, match="card"):
        manager.add(tool)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_006",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_006(rust: Any) -> None:
    """PYBIND-021 边界：返回串稳定为 added_<name>。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_006")
    assert manager.add(rust.ToolCard("t", "tool1", "d")) == "added_tool1"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_021_015",
    testpoint_ref="TP-IF-021",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_021_015(rust: Any) -> None:
    """PYBIND-021 边界：add_callback_tool 前缀稳定为 added_callback_。"""
    manager = _new_ability_manager(rust, "TC_IF_PYBIND_SURFACE_021_015")
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    assert manager.add_callback_tool(tool).startswith("added_callback_")


# ---------------------------------------------------------------------------
# TP-IF-022 CallbackTool（IF-PYBIND-022）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_001",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_001(rust: Any) -> None:
    """PYBIND-022 正常：构造后 card getter 回读 ToolCard。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    assert isinstance(tool.card, rust.ToolCard)
    assert tool.card.id == "t"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_002",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_002(rust: Any) -> None:
    """PYBIND-022 正常：invoke 原样返回回调结果。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    assert tool.invoke({"a": 1}) == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_004",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_004(rust: Any) -> None:
    """PYBIND-022 正常：invoke_json 对合法 JSON 返回 JSON 字符串。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    result = tool.invoke_json('{"a":1}')
    assert isinstance(result, str)
    assert loads(result) == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_008",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_008(rust: Any) -> None:
    """PYBIND-022 正常：card getter 返回 ToolCard（case_name 口径；YAML observable 有误）。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    assert isinstance(tool.card, rust.ToolCard)
    assert tool.card.id == "t"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_009",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_009(rust: Any) -> None:
    """PYBIND-022 正常：invoke 返回回调 dict（YAML observable 有误）。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    assert tool.invoke({"a": 1}) == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_010",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_010(rust: Any) -> None:
    """PYBIND-022 正常：invoke 返回回调标量（YAML observable 有误）。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: 42)
    assert tool.invoke({}) == 42


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_011",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_011(rust: Any) -> None:
    """PYBIND-022 正常：invoke_json 返回合法 JSON 串。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    assert isinstance(tool.invoke_json('{"a":1}'), str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_012",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_012(rust: Any) -> None:
    """PYBIND-022 正常：回调确实收到传入的 inputs。"""
    seen: dict[str, Any] = {}

    def callback(inputs: dict[str, Any]) -> dict[str, Any]:
        seen["value"] = inputs
        return inputs

    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), callback)
    assert tool.invoke({"x": 2}) == {"x": 2}
    assert seen["value"] == {"x": 2}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_013",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_013(rust: Any) -> None:
    """PYBIND-022 正常：嵌套 dict 入参原样透传。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    assert tool.invoke({"a": {"b": 1}}) == {"a": {"b": 1}}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_014",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_014(rust: Any) -> None:
    """PYBIND-022 正常：card.name 回读。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "named", "d"), lambda inputs: inputs)
    assert tool.card.name == "named"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_003",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_003(rust: Any) -> None:
    """PYBIND-022 异常：回调抛 ValueError 原样透传。"""

    def callback(inputs: dict[str, Any]) -> Any:
        raise ValueError("boom")

    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), callback)
    with pytest.raises(ValueError, match="boom"):
        tool.invoke({})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_007",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_007(rust: Any) -> None:
    """PYBIND-022 异常：callback 不可调用时构造抛 TypeError（按 YAML 规格）。"""
    with pytest.raises(TypeError, match="callback"):
        rust.CallbackTool(rust.ToolCard("t", "n", "d"), 123)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_015",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_015(rust: Any) -> None:
    """PYBIND-022 异常：card=None 抛 TypeError（含 card）。"""
    with pytest.raises(TypeError, match="card"):
        rust.CallbackTool(None, lambda inputs: inputs)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_016",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_016(rust: Any) -> None:
    """PYBIND-022 异常：invoke 非 dict 抛 TypeError（含 inputs）。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    with pytest.raises(TypeError, match="inputs"):
        tool.invoke("x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_017",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_017(rust: Any) -> None:
    """PYBIND-022 异常：invoke_json 非 str 抛 TypeError（含 inputs_json）。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    with pytest.raises(TypeError, match="inputs_json"):
        tool.invoke_json(1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_005",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_005(rust: Any) -> None:
    """PYBIND-022 边界：非法 JSON 当字符串透传，不抛异常。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    result = tool.invoke_json("not-json")
    assert isinstance(result, str)
    assert loads(result) == "not-json"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_006",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_006(rust: Any) -> None:
    """PYBIND-022 边界：空 dict 入参回调收到 {}。"""
    seen: dict[str, Any] = {}

    def callback(inputs: dict[str, Any]) -> dict[str, Any]:
        seen["value"] = inputs
        return inputs

    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), callback)
    assert tool.invoke({}) == {}
    assert seen["value"] == {}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_018",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_018(rust: Any) -> None:
    """PYBIND-022 边界：数组 JSON 被接受并返回 JSON 字符串。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    result = tool.invoke_json("[1,2]")
    assert isinstance(result, str)
    assert loads(result) == [1, 2]


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_019",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_019(rust: Any) -> None:
    """PYBIND-022 边界：回调返回 None 时 invoke 返回 None。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: None)
    assert tool.invoke({}) is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_022_020",
    testpoint_ref="TP-IF-022",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_022_020(rust: Any) -> None:
    """PYBIND-022 边界：数字串被接受并返回 JSON 字符串。"""
    tool = rust.CallbackTool(rust.ToolCard("t", "n", "d"), lambda inputs: inputs)
    result = tool.invoke_json("123")
    assert isinstance(result, str)
    assert loads(result) == 123


# ---------------------------------------------------------------------------
# TP-IF-023 McpClient（IF-PYBIND-023）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_003",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_003(rust: Any) -> None:
    """PYBIND-023 正常：合法 stdio 配置构造后 server_name 回读。"""
    client = rust.McpClient(_mcp_config(server_name="n"))
    assert client.server_name == "n"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_005",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_005(rust: Any) -> None:
    """PYBIND-023 正常：client_type=sse 可构造。"""
    client = rust.McpClient(_mcp_http_config("sse"))
    assert isinstance(client, rust.McpClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_006",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_006(rust: Any) -> None:
    """PYBIND-023 正常：streamable-http 连字符别名归一后可构造。"""
    client = rust.McpClient(_mcp_http_config("streamable-http"))
    assert isinstance(client, rust.McpClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_008",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_008(rust: Any) -> None:
    """PYBIND-023 正常：连接 stdio stub 返回 True。"""
    client = rust.McpClient(_mcp_config())
    try:
        assert client.connect(3, 5.0) is True
    finally:
        client.disconnect(5.0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_010",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_010(rust: Any) -> None:
    """PYBIND-023 正常：断开返回 bool。"""
    client = rust.McpClient(_mcp_config())
    assert client.connect(0, 10.0) is True
    assert isinstance(client.disconnect(5.0), bool)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_011",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_011(mcp_client: Any) -> None:
    """PYBIND-023 正常：list_tools 返回 JSON 数组。"""
    assert isinstance(loads(mcp_client.list_tools(5.0)), list)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_013",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_013(mcp_client: Any) -> None:
    """PYBIND-023 正常：call_tool 返回 JSON 字符串。"""
    assert isinstance(mcp_client.call_tool("echo", '{"a":1}', 5.0), str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_018",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_018(mcp_client: Any) -> None:
    """PYBIND-023 正常：call_tool 显式 timeout 返回字符串。"""
    result = mcp_client.call_tool("echo", "{}", 10.0)
    assert isinstance(result, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_021",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_021(mcp_client: Any) -> None:
    """PYBIND-023 正常：server_name getter 返回 str。"""
    assert isinstance(mcp_client.server_name, str)
    assert mcp_client.server_name == "n"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_023",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_023(mcp_client: Any) -> None:
    """PYBIND-023 正常：call_tool 结果可解析。"""
    result = mcp_client.call_tool("echo", "{}", 5.0)
    assert isinstance(result, str)
    assert loads(result) is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_024",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_024(mcp_client: Any) -> None:
    """PYBIND-023 正常：list_tools 元素含 name。"""
    tools = loads(mcp_client.list_tools(5.0))
    assert isinstance(tools, list)
    assert all("name" in tool for tool in tools)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_025",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_025(mcp_client: Any) -> None:
    """PYBIND-023 正常：list_tools 元素含 server_name。"""
    tools = loads(mcp_client.list_tools(5.0))
    assert isinstance(tools, list)
    assert all("server_name" in tool for tool in tools)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_026",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_026(rust: Any) -> None:
    """PYBIND-023 正常：connect 返回 bool。"""
    client = rust.McpClient(_mcp_config())
    try:
        assert isinstance(client.connect(3, 5.0), bool)
    finally:
        client.disconnect(5.0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_027",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_027(rust: Any) -> None:
    """PYBIND-023 正常：disconnect 返回 bool。"""
    client = rust.McpClient(_mcp_config())
    assert client.connect(0, 10.0) is True
    assert isinstance(client.disconnect(5.0), bool)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_028",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_028(mcp_client: Any) -> None:
    """PYBIND-023 正常：call_tool 空对象 args 可解析。"""
    result = mcp_client.call_tool("echo", "{}", 5.0)
    assert isinstance(result, str)
    assert loads(result) is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_029",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_029(mcp_client: Any) -> None:
    """PYBIND-023 正常：server_name 为 str（case_name 口径；YAML observable 有误）。"""
    assert isinstance(mcp_client.server_name, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_030",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_030(rust: Any) -> None:
    """PYBIND-023 正常：connect retry_times=0 被接受并返回 bool。"""
    client = rust.McpClient(_mcp_config())
    try:
        assert isinstance(client.connect(0, 5.0), bool)
    finally:
        client.disconnect(5.0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_031",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_031(mcp_client: Any) -> None:
    """PYBIND-023 正常：list_tools 返回 list。"""
    assert isinstance(loads(mcp_client.list_tools(5.0)), list)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_032",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_032(mcp_client: Any) -> None:
    """PYBIND-023 正常：call_tool 嵌套对象 args 可解析。"""
    result = mcp_client.call_tool("echo", '{"a":{"b":1}}', 5.0)
    assert isinstance(result, str)
    assert loads(result) is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_033",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_033(rust: Any) -> None:
    """PYBIND-023 正常：client_type=stdio 可构造。"""
    client = rust.McpClient(_mcp_config(client_type="stdio"))
    assert isinstance(client, rust.McpClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_001",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_001(rust: Any) -> None:
    """PYBIND-023 异常：非法 JSON 配置抛 RuntimeError（parse config failed）。"""
    with pytest.raises(RuntimeError, match="parse config failed"):
        rust.McpClient("not-json")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_002",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_002(rust: Any) -> None:
    """PYBIND-023 异常：缺 server_path 抛 RuntimeError（parse config failed）。"""
    with pytest.raises(RuntimeError, match="parse config failed"):
        rust.McpClient(json.dumps({"server_id": "s", "server_name": "n"}))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_004",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_004(rust: Any) -> None:
    """PYBIND-023 异常：未知 client_type 抛 RuntimeError（create_client failed）。"""
    with pytest.raises(RuntimeError, match="create_client failed"):
        rust.McpClient(_mcp_config(client_type="bad"))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_012",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_012(rust: Any) -> None:
    """PYBIND-023 异常：不可达时 list_tools 抛 RuntimeError（list_tools failed）。"""
    client = rust.McpClient(_mcp_http_config("streamable_http"))
    with pytest.raises(RuntimeError, match="list_tools failed"):
        client.list_tools(1.0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_016",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_016(rust: Any) -> None:
    """PYBIND-023 异常：retry_times 负数抛 OverflowError。"""
    client = rust.McpClient(_mcp_config())
    with pytest.raises(OverflowError, match="can't convert negative int to unsigned"):
        client.connect(-1, 5.0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_020",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_020(mcp_client: Any) -> None:
    """PYBIND-023 异常：tool_name=int 抛 TypeError（含 tool_name）。"""
    with pytest.raises(TypeError, match="tool_name"):
        mcp_client.call_tool(1, "{}", 5.0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_034",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_034(rust: Any) -> None:
    """PYBIND-023 异常：config_json 非 str 抛 TypeError（含 config_json）。"""
    with pytest.raises(TypeError, match="config_json"):
        rust.McpClient(123)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_037",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_037(rust: Any) -> None:
    """PYBIND-023 异常：server_id=int 配置抛 RuntimeError（parse config failed）。"""
    with pytest.raises(RuntimeError, match="parse config failed"):
        rust.McpClient(
            json.dumps({"server_id": 1, "server_name": "n", "server_path": "p"})
        )


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_038",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_038(mcp_client: Any) -> None:
    """PYBIND-023 异常：缺 args_json 抛 TypeError（含 args_json）。"""
    with pytest.raises(TypeError, match="args_json"):
        mcp_client.call_tool("echo")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_007",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_007(rust: Any) -> None:
    """PYBIND-023 边界：大写 SSE 被识别。"""
    client = rust.McpClient(_mcp_http_config("SSE"))
    assert isinstance(client, rust.McpClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_009",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_009(rust: Any) -> None:
    """PYBIND-023 边界：不可达时 connect 返回 False。"""
    client = rust.McpClient(_mcp_http_config("streamable_http"))
    assert client.connect(1, 1.0) is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_014",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_023_014(mcp_client: Any) -> None:
    """PYBIND-023 边界：非法 args_json 静默按 Null 处理（D-14 known-gap）。"""
    assert loads(mcp_client.call_tool("echo", "not-json", 5.0)) == "echo: "


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_015",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_015(mcp_client: Any) -> None:
    """PYBIND-023 边界：args_json 空串返回字符串。"""
    result = mcp_client.call_tool("echo", "", 5.0)
    assert isinstance(result, str)
    assert loads(result) == "echo: "


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_017",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_017(rust: Any) -> None:
    """PYBIND-023 边界：timeout<0 走 NO_TIMEOUT 哨兵，连接正常返回 True。"""
    client = rust.McpClient(_mcp_config())
    try:
        result = client.connect(1, -1.0)
        assert isinstance(result, bool)
        assert result is True
    finally:
        client.disconnect(5.0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_019",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_023_019(mcp_client: Any) -> None:
    """PYBIND-023 边界：list_tools 元素含 input_params 键（D-26 known-gap）。"""
    tools = loads(mcp_client.list_tools(5.0))
    assert all("input_params" in tool for tool in tools)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_022",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_022(rust: Any) -> None:
    """PYBIND-023 边界：connect timeout=0 返回 bool。"""
    client = rust.McpClient(_mcp_config())
    try:
        assert isinstance(client.connect(1, 0.0), bool)
    finally:
        client.disconnect(5.0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_035",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_035(rust: Any) -> None:
    """PYBIND-023 边界：timeout 大值 60 被接受并返回 bool。"""
    client = rust.McpClient(_mcp_config())
    try:
        assert isinstance(client.connect(1, 60.0), bool)
    finally:
        client.disconnect(5.0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_036",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_036(mcp_client: Any) -> None:
    """PYBIND-023 边界：list_tools 返回可解析数组串。"""
    result = mcp_client.list_tools(5.0)
    assert isinstance(result, str)
    assert isinstance(loads(result), list)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_039",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_039(mcp_client: Any) -> None:
    """PYBIND-023 边界：args_json=null 可解析。"""
    result = mcp_client.call_tool("echo", "null", 5.0)
    assert isinstance(result, str)
    assert loads(result) is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_023_040",
    testpoint_ref="TP-IF-023",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_023_040(mcp_client: Any) -> None:
    """PYBIND-023 边界：连续两次 list_tools 结果稳定。"""
    first = loads(mcp_client.list_tools(5.0))
    second = loads(mcp_client.list_tools(5.0))
    assert isinstance(first, list)
    assert isinstance(second, list)
    assert first == second


# ---------------------------------------------------------------------------
# TP-IF-024 A2aClient（IF-PYBIND-024）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_003",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_003(rust: Any) -> None:
    """PYBIND-024 正常：合法 endpoint 构造后回读。"""
    client = rust.A2aClient(_a2a_config())
    assert client.endpoint == A2A_ENDPOINT


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_006",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_006(rust: Any) -> None:
    """PYBIND-024 正常：auth_headers dict 被接受。"""
    client = rust.A2aClient(_a2a_config(auth_headers={"X": "1"}))
    assert isinstance(client, rust.A2aClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_007",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_007(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 正常：合法请求 send_message 返回 str。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    result = await asyncio.to_thread(client.send_message, json.dumps({"query": "hi"}))
    assert isinstance(result, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_011",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_011(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 正常：send_streaming 返回异步迭代器。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    iterator = await asyncio.to_thread(
        client.send_streaming, json.dumps({"query": "hi"})
    )
    assert hasattr(iterator, "__aiter__")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_012",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_012(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 正常：get_task 返回 Task JSON dict。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    task_id = await asyncio.to_thread(_create_task, a2a_server)
    result = await asyncio.to_thread(client.get_task, task_id)
    assert isinstance(loads(result), dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_014",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_014(rust: Any) -> None:
    """PYBIND-024 正常：destroy 返回 None。"""
    client = rust.A2aClient(_a2a_config())
    assert client.destroy() is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_017",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_017(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 正常：timeout 正数生效，send_message 返回 str。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    result = await asyncio.to_thread(
        client.send_message, json.dumps({"query": "hi"}), 5.0
    )
    assert isinstance(result, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_021",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_021(rust: Any) -> None:
    """PYBIND-024 正常：endpoint 为 str（case_name 口径；YAML observable 有误）。"""
    client = rust.A2aClient(_a2a_config())
    assert isinstance(client.endpoint, str)
    assert client.endpoint == A2A_ENDPOINT


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_022",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_022(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 正常：send_message 返回最终文本 str。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    result = await asyncio.to_thread(client.send_message, json.dumps({"query": "hi"}))
    assert isinstance(result, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_023",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_023(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 正常：send_message 合并文本为 str。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    result = await asyncio.to_thread(client.send_message, json.dumps({"query": "hi"}))
    assert isinstance(result, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_024",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_024(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 正常：send_streaming 返回异步迭代器。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    iterator = await asyncio.to_thread(
        client.send_streaming, json.dumps({"query": "hi"})
    )
    assert hasattr(iterator, "__aiter__")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_025",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_025(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 正常：get_task 返回可解析的 Task JSON 串。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    task_id = await asyncio.to_thread(_create_task, a2a_server)
    result = await asyncio.to_thread(client.get_task, task_id)
    assert isinstance(result, str)
    assert isinstance(loads(result), dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_026",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_026(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 正常：get_task 结果可解析为 dict。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    task_id = await asyncio.to_thread(_create_task, a2a_server)
    result = await asyncio.to_thread(client.get_task, task_id)
    assert isinstance(loads(result), dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_027",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_027(rust: Any) -> None:
    """PYBIND-024 正常：destroy 返回 None。"""
    client = rust.A2aClient(_a2a_config())
    assert client.destroy() is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_028",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_028(rust: Any) -> None:
    """PYBIND-024 正常：streaming=True 显式构造成功（无 streaming getter）。"""
    client = rust.A2aClient(_a2a_config(streaming=True))
    assert isinstance(client, rust.A2aClient)
    assert client.endpoint == A2A_ENDPOINT


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_029",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_029(rust: Any) -> None:
    """PYBIND-024 正常：verify_ssl=False 显式构造成功（无 verify_ssl getter）。"""
    client = rust.A2aClient(_a2a_config(verify_ssl=False))
    assert isinstance(client, rust.A2aClient)
    assert client.endpoint == A2A_ENDPOINT


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_030",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_030(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 正常：带 conversation_id 的 send_message 返回 str。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    result = await asyncio.to_thread(
        client.send_message, json.dumps({"query": "hi", "conversation_id": "c1"})
    )
    assert isinstance(result, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_031",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_031(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 正常：带 metadata 的 send_message 返回 str。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    result = await asyncio.to_thread(
        client.send_message, json.dumps({"query": "hi", "metadata": {"k": "v"}})
    )
    assert isinstance(result, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_032",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_032(rust: Any) -> None:
    """PYBIND-024 正常：位置参数 config_json 可构造。"""
    client = rust.A2aClient(_a2a_config())
    assert isinstance(client, rust.A2aClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_001",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_001(rust: Any) -> None:
    """PYBIND-024 异常：非法 JSON 配置抛 RuntimeError（parse config failed）。"""
    with pytest.raises(RuntimeError, match="parse config failed"):
        rust.A2aClient("not-json")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_002",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_002(rust: Any) -> None:
    """PYBIND-024 异常：缺 endpoint 抛 RuntimeError（parse config failed）。"""
    with pytest.raises(RuntimeError, match="parse config failed"):
        rust.A2aClient(json.dumps({"streaming": True}))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_009",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_009(rust: Any) -> None:
    """PYBIND-024 异常：非法 JSON 请求抛 RuntimeError（parse request）。"""
    client = rust.A2aClient(_a2a_config())
    with pytest.raises(RuntimeError, match="parse request"):
        client.send_message("not-json")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_010",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_010(rust: Any) -> None:
    """PYBIND-024 异常：服务不可达时 send_message 抛 RuntimeError。"""
    client = rust.A2aClient(json.dumps({"endpoint": A2A_UNREACHABLE}))
    with pytest.raises(RuntimeError, match="send_message failed"):
        client.send_message(json.dumps({"query": "hi"}))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_013",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_013(rust: Any) -> None:
    """PYBIND-024 异常：task_id=int 抛 TypeError（含 task_id）。"""
    client = rust.A2aClient(_a2a_config())
    with pytest.raises(TypeError, match="task_id"):
        client.get_task(1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_018",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_018(rust: Any) -> None:
    """PYBIND-024 异常：card 非 dict 抛 RuntimeError（按 YAML 规格）。"""
    with pytest.raises(RuntimeError, match="parse config failed"):
        rust.A2aClient(_a2a_config(card=[]))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_033",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_033(rust: Any) -> None:
    """PYBIND-024 异常：缺 task_id 抛 TypeError（含 task_id）。"""
    client = rust.A2aClient(_a2a_config())
    with pytest.raises(TypeError, match="task_id"):
        client.get_task()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_034",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_034(rust: Any) -> None:
    """PYBIND-024 异常：request_json=None 抛 TypeError（含 request_json）。"""
    client = rust.A2aClient(_a2a_config())
    with pytest.raises(TypeError, match="request_json"):
        client.send_message(None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_038",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_038(rust: Any) -> None:
    """PYBIND-024 异常：config_json 非 str 抛 TypeError（含 config_json）。"""
    with pytest.raises(TypeError, match="config_json"):
        rust.A2aClient(123)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_040",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_040(rust: Any) -> None:
    """PYBIND-024 异常：send_streaming 非法 JSON 请求抛 RuntimeError。"""
    client = rust.A2aClient(_a2a_config())
    with pytest.raises(RuntimeError, match="parse request"):
        client.send_streaming("not-json")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_004",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_004(rust: Any) -> None:
    """PYBIND-024 边界：不传 streaming 时按默认参数构造成功。"""
    client = rust.A2aClient(_a2a_config())
    assert isinstance(client, rust.A2aClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_005",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_005(rust: Any) -> None:
    """PYBIND-024 边界：不传 verify_ssl 时按默认参数构造成功。"""
    client = rust.A2aClient(_a2a_config())
    assert isinstance(client, rust.A2aClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_008",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_008(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 边界：空请求串映射 Null，core 要求 JSON 对象 → RuntimeError。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    with pytest.raises(RuntimeError, match="JSON object"):
        await asyncio.to_thread(client.send_message, "")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_016",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_016(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 边界：timeout<0 走默认超时，不立即超时。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    result = await asyncio.to_thread(
        client.send_message, json.dumps({"query": "hi"}), -1.0
    )
    assert isinstance(result, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_019",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_019(rust: Any) -> None:
    """PYBIND-024 边界：endpoint 回读与配置一致。"""
    client = rust.A2aClient(_a2a_config())
    assert client.endpoint == A2A_ENDPOINT


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_020",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_020(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 边界：timeout=0 时 send_message 返回 str。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    result = await asyncio.to_thread(
        client.send_message, json.dumps({"query": "hi"}), 0.0
    )
    assert isinstance(result, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_035",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_035(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 边界：query 为空时 send_message 返回 str。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    result = await asyncio.to_thread(client.send_message, '{"query":""}')
    assert isinstance(result, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_036",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_036(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 边界：timeout=180 边界值被接受。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    result = await asyncio.to_thread(
        client.send_message, json.dumps({"query": "hi"}), 180.0
    )
    assert isinstance(result, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_037",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_024_037(rust: Any, a2a_server: Any) -> None:
    """PYBIND-024 边界：send_streaming timeout=-1 被接受并返回异步迭代器。"""
    client = rust.A2aClient(json.dumps({"endpoint": _server_endpoint(a2a_server)}))
    iterator = await asyncio.to_thread(
        client.send_streaming, json.dumps({"query": "hi"}), -1.0
    )
    assert hasattr(iterator, "__aiter__")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_024_039",
    testpoint_ref="TP-IF-024",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_024_039(rust: Any) -> None:
    """PYBIND-024 异常：空 endpoint 构造应抛 RuntimeError。"""
    with pytest.raises(RuntimeError, match="endpoint"):
        rust.A2aClient(json.dumps({"endpoint": ""}))
