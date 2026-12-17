"""Python/PyO3 绑定面 B11 批次：TP-IF-047 ~ TP-IF-049（S17~S19 基础补充）。

覆盖 S17 P1 基础接口补充、S18 参数取值约定增量、S19 参数取值补差三组用例，
每条用例对应一个 ``test_<tc_id 小写>`` 函数，并通过 ``@pytest.mark.tc``
保留 tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``rust`` / ``a2a_server`` 夹具与
``mcp_stdio_stub.py`` 的 stdio MCP 桩；本文件不修改 conftest/harness/pytest.ini，
也不引入三方依赖。
"""

from __future__ import annotations

import asyncio
import json
import sys
import urllib.request
from pathlib import Path
from typing import Any

import pytest

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"

# 仓库根 mcp_stdio_stub.py：本文件位于 <tests>/if/fea-pybindsurface/ 下。
MCP_STUB = Path(__file__).resolve().parent / "mcp_stdio_stub.py"


def _mcp_config(client_type: str = "stdio", server_path: str | None = None) -> str:
    """构造 McpClient 配置 JSON；stdio 指向仓内 MCP 桩，HTTP 类仅为构造期使用。"""
    if client_type == "stdio":
        path = server_path or str(MCP_STUB)
        params = {"command": sys.executable, "args": [path]}
    else:
        path = server_path or "http://127.0.0.1:9/mcp"
        params = {"url": path}
    return json.dumps(
        {
            "server_id": "s1",
            "server_name": "stub",
            "server_path": path,
            "client_type": client_type,
            "params": params,
        }
    )


def _post(url: str, body: dict[str, Any], timeout: float = 15.0) -> tuple[int, bytes]:
    """向 A2A JSON-RPC 端点发送 POST，返回 (status, body)。"""
    request = urllib.request.Request(
        url,
        data=json.dumps(body).encode("utf-8"),
        headers={"Content-Type": "application/json", "Accept": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return response.status, response.read()


def _get(url: str, timeout: float = 5.0) -> tuple[int, bytes]:
    """向 A2A 服务端发送 GET，返回 (status, body)。"""
    with urllib.request.urlopen(url, timeout=timeout) as response:
        return response.status, response.read()


class _DummyTool:
    """最小工具桩：提供 ``.card`` 与 ``._rust_invoke``（add_tool 前置要求）。"""

    def __init__(self, rust: Any) -> None:
        self.card = rust.ToolCard("dummy", "dummy", "dummy", {})

    async def _rust_invoke(self, *args: Any, **kwargs: Any) -> None:
        """工具调用桩，用例只验证注册期类型检查，不执行真实调用。"""
        return None


@pytest.fixture()
def sys_op(tmp_path: Path, rust: Any) -> Any:
    """注册并取回 LOCAL 模式的 SysOperation，工作目录为用例私有临时目录。"""
    card = rust.SysOperationCard(
        mode=rust.OperationMode.LOCAL,
        work_config=rust.LocalWorkConfig(work_dir=str(tmp_path)),
    )
    assert rust.Runner.resource_mgr.add_sys_operation(card) == (
        f"registered_sysop_{card.id}"
    )
    operation = rust.Runner.resource_mgr.get_sys_operation(card.id)
    assert operation is not None
    return operation


# ---------------------------------------------------------------------------
# TP-IF-047 S17 P1 基础接口补充
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_001",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_047_001(a2a_server: Any) -> None:
    """PYBIND-047 正常：A2aServer ListTasks 空结果省略或为空数组。"""
    body = {"jsonrpc": "2.0", "id": "1", "method": "ListTasks", "params": {}}
    status, raw = await asyncio.to_thread(
        _post, f"{a2a_server.base_url}/a2a/jsonrpc/", body
    )
    assert status == 200
    payload = json.loads(raw)
    assert payload["result"].get("tasks", []) == []


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_002",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_047_002(a2a_server: Any) -> None:
    """PYBIND-047 正常：Agent Card 可发现且 name=demo。"""
    status, raw = await asyncio.to_thread(
        _get, f"{a2a_server.base_url}/.well-known/agent-card.json"
    )
    assert status == 200
    card = json.loads(raw)
    assert card["name"] == "demo"
    assert len(card["supportedInterfaces"]) >= 1


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_003",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_003(rust: Any) -> None:
    """PYBIND-047 正常：McpClient client_type=SSE 大写可构造。"""
    client = rust.McpClient(_mcp_config("SSE", "http://127.0.0.1:9/sse"))
    assert isinstance(client, rust.McpClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_004",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_004(rust: Any) -> None:
    """PYBIND-047 正常：client_type=streamable-http 连字符可构造。"""
    client = rust.McpClient(_mcp_config("streamable-http", "http://127.0.0.1:9/mcp"))
    assert isinstance(client, rust.McpClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_005",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_005(rust: Any) -> None:
    """PYBIND-047 正常：client_type=stdio 可构造。"""
    client = rust.McpClient(_mcp_config())
    assert isinstance(client, rust.McpClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_006",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_047_006(sys_op: Any) -> None:
    """PYBIND-047 正常：execute_code language=node 输出 hi。"""
    result = await sys_op.code().execute_code('console.log("hi")', language="node")
    assert result.code == 0, f"expected code=0, got {result.code}: {result.message}"
    assert result.data.exit_code == 0
    assert "hi" in result.data.stdout


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_007",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_047_007(sys_op: Any) -> None:
    """PYBIND-047 正常：execute_code language=js（node 别名）输出 hi。"""
    result = await sys_op.code().execute_code('console.log("hi")', language="js")
    assert result.code == 0, f"expected code=0, got {result.code}: {result.message}"
    assert result.data.exit_code == 0
    assert "hi" in result.data.stdout


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_008",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_047_008(sys_op: Any) -> None:
    """PYBIND-047 异常：language=ruby 不支持，返回 SYS_OPERATION_ERROR。"""
    result = await sys_op.code().execute_code("puts 1", language="ruby")
    assert result.code == 199000
    assert "ruby is not supported" in result.message


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_009",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_047_009(sys_op: Any, tmp_path: Path) -> None:
    """PYBIND-047 正常：二进制文件按 lossy UTF-8 读取含替换符。"""
    (tmp_path / "bin.dat").write_bytes(b"\xff\xfe\x00abc")
    result = await sys_op.fs().read_file("bin.dat")
    assert result.code == 0, f"expected code=0, got {result.code}: {result.message}"
    assert "�" in result.data.content


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_010",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_047_010(sys_op: Any, tmp_path: Path) -> None:
    """PYBIND-047 正常：1MB 文件完整读取，长度 1048576。"""
    (tmp_path / "large.txt").write_text("x" * 1048576, encoding="utf-8")
    result = await sys_op.fs().read_file("large.txt")
    assert result.code == 0, f"expected code=0, got {result.code}: {result.message}"
    assert len(result.data.content) == 1048576


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_011",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_011(rust: Any) -> None:
    """PYBIND-047 异常：max_tokens=2**53 超出 u32，抛 OverflowError。"""
    with pytest.raises(OverflowError, match="too large"):
        rust.ModelRequestConfig("m", max_tokens=2**53)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_012",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_012(rust: Any) -> None:
    """PYBIND-047 异常：configure_prompt_template(set) 抛 TypeError。"""
    with pytest.raises(TypeError, match="Sequence"):
        rust.ReActAgentConfig().configure_prompt_template({1})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_013",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_013(rust: Any) -> None:
    """PYBIND-047 正常：tuple 属于 Sequence，可被接受。"""
    config = rust.ReActAgentConfig().configure_prompt_template(({},))
    assert isinstance(config, rust.ReActAgentConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_014",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_014(rust: Any) -> None:
    """PYBIND-047 异常：BaseCard description=None 抛 TypeError。"""
    with pytest.raises(TypeError, match="description"):
        rust.BaseCard(description=None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_015",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_015(rust: Any) -> None:
    """PYBIND-047 异常：verify_ssl=1 非 bool，抛 TypeError。"""
    with pytest.raises(TypeError, match="verify_ssl"):
        rust.ModelClientConfig("OpenAI", "k", "https://x", 1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_016",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_016(rust: Any) -> None:
    """PYBIND-047 异常：custom_headers=[] 非 dict，抛 TypeError。"""
    with pytest.raises(TypeError, match="custom_headers"):
        rust.ModelClientConfig("OpenAI", "k", "https://x", False, [])


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_017",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_017(rust: Any) -> None:
    """PYBIND-047 正常：BaseError details/cause 可回读。"""
    from openjiuwenrust.core.common.exception.errors import BaseError

    exc = BaseError(rust.StatusCode.ERROR, details={"a": 1}, cause=ValueError("x"))
    assert exc.details == {"a": 1}
    assert isinstance(exc.cause, ValueError)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_018",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_018(rust: Any) -> None:
    """PYBIND-047 正常：非工具 status 映射 FrameworkError。"""
    from openjiuwenrust.core.common.exception.errors import FrameworkError, build_error

    assert isinstance(build_error(rust.StatusCode.PARAM_ERROR), FrameworkError)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_019",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_019(rust: Any) -> None:
    """PYBIND-047 正常：工具 status 映射 ExecutionError。"""
    from openjiuwenrust.core.common.exception.errors import ExecutionError, build_error

    error = build_error(rust.StatusCode.TOOL_EXECUTION_ERROR)
    assert isinstance(error, ExecutionError)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_047_020",
    testpoint_ref="TP-IF-047",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_047_020() -> None:
    """PYBIND-047 正常：AgentResult 忽略未知字段。"""
    from openjiuwenrust.core.single_agent.schema.agent_result import AgentResult

    result = AgentResult(unknown=1)
    assert "unknown" not in result.model_dump()


# ---------------------------------------------------------------------------
# TP-IF-048 S18 参数取值约定增量
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_001",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_001(rust: Any) -> None:
    """PYBIND-048 异常：OutputSchema.index=2**53 超出 u32，抛 OverflowError。"""
    with pytest.raises(OverflowError, match="too large"):
        rust.OutputSchema("x", 2**53, {})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_002",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_002(rust: Any) -> None:
    """PYBIND-048 异常：configure_max_iterations=2**53 抛 OverflowError。"""
    with pytest.raises(OverflowError, match="too large"):
        rust.ReActAgentConfig().configure_max_iterations(2**53)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_003",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_003(rust: Any) -> None:
    """PYBIND-048 异常：McpClient.connect retry_times=2**53 抛 OverflowError。"""
    client = rust.McpClient(_mcp_config())
    with pytest.raises(OverflowError, match="too large"):
        client.connect(2**53, 0.1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_004",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_004(rust: Any) -> None:
    """PYBIND-048 正常：temperature=2**53+1 按 f64 舍入。"""
    config = rust.ModelRequestConfig("m", temperature=2**53 + 1)
    assert config.temperature == 9007199254740992.0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_005",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_005(rust: Any) -> None:
    """PYBIND-048 正常：top_p=2**53+1 按 f64 舍入。"""
    config = rust.ModelRequestConfig("m", top_p=2**53 + 1)
    assert config.top_p == 9007199254740992.0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_006",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_006(rust: Any) -> None:
    """PYBIND-048 异常：RunnerConfig distributed_mode=1 非 bool，抛 TypeError。"""
    with pytest.raises(TypeError, match="distributed_mode"):
        rust.RunnerConfig(distributed_mode=1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_007",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_007(rust: Any) -> None:
    """PYBIND-048 异常：ResourceMgr.add_tool refresh=1 非 bool，抛 TypeError。"""
    with pytest.raises(TypeError, match="refresh"):
        rust.Runner.resource_mgr.add_tool(_DummyTool(rust), refresh=1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_008",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_008(rust: Any) -> None:
    """PYBIND-048 异常：A2aClient timeout 字符串在类型转换期抛 TypeError。"""
    client = rust.A2aClient('{"endpoint":"http://127.0.0.1:1/a2a/jsonrpc/"}')
    with pytest.raises(TypeError, match="timeout"):
        client.send_message('{"query":"x"}', "10")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_009",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_009(rust: Any) -> None:
    """PYBIND-048 正常：CheckpointerConfig None 与缺省均落空 dict。"""
    assert rust.CheckpointerConfig(conf=None).conf == {}
    assert rust.CheckpointerConfig().conf == {}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_010",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_010(rust: Any) -> None:
    """PYBIND-048 正常：LocalWorkConfig None 与缺省均落 None。"""
    assert rust.LocalWorkConfig().work_dir is None
    assert rust.LocalWorkConfig(work_dir=None).work_dir is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_011",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_011(rust: Any) -> None:
    """PYBIND-048 正常：256 元素 prompt_template 列表被接受。"""
    config = rust.ReActAgentConfig().configure_prompt_template([{}] * 256)
    assert isinstance(config, rust.ReActAgentConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_012",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_012(rust: Any) -> None:
    """PYBIND-048 正常：256 键 input_params dict 被接受。"""
    params = {f"k{index}": "v" for index in range(256)}
    card = rust.ToolCard("t", "t", "d", params)
    assert isinstance(card, rust.ToolCard)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_013",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_013(rust: Any) -> None:
    """PYBIND-048 异常：max_tokens=2**63 超出 u32，抛 OverflowError。"""
    with pytest.raises(OverflowError, match="too large"):
        rust.ModelRequestConfig("m", max_tokens=2**63)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_048_014",
    testpoint_ref="TP-IF-048",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_048_014(rust: Any) -> None:
    """PYBIND-048 异常：OutputSchema.index=2**63 超出 u32，抛 OverflowError。"""
    with pytest.raises(OverflowError, match="too large"):
        rust.OutputSchema("x", 2**63, {})


# ---------------------------------------------------------------------------
# TP-IF-049 S19 参数取值补差
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_001",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_049_001(rust: Any) -> None:
    """PYBIND-049 边界：257 字符 BaseCard.name 预期失败（v2.3）。"""
    with pytest.raises(ValueError, match="257"):
        rust.BaseCard(name="a" * 257)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_002",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_049_002(rust: Any) -> None:
    """PYBIND-049 边界：257 元素 prompt_template 预期失败（v2.3）。"""
    with pytest.raises(ValueError, match="257"):
        rust.ReActAgentConfig().configure_prompt_template([{}] * 257)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_003",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_049_003(rust: Any) -> None:
    """PYBIND-049 边界：257 键 input_params 预期失败（v2.3）。"""
    params = {f"k{index}": "v" for index in range(257)}
    with pytest.raises(ValueError, match="257"):
        rust.ToolCard("t", "t", "d", params)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_004",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_049_004(rust: Any) -> None:
    """PYBIND-049 异常：verify_ssl=0 非 bool，抛 TypeError。"""
    with pytest.raises(TypeError, match="verify_ssl"):
        rust.ModelClientConfig("OpenAI", "k", "https://x", 0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_005",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_049_005(rust: Any) -> None:
    """PYBIND-049 异常：distributed_mode='false' 非 bool，抛 TypeError。"""
    with pytest.raises(TypeError, match="distributed_mode"):
        rust.RunnerConfig(distributed_mode="false")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_006",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_049_006(sys_op: Any) -> None:
    """PYBIND-049 边界：u64 timeout=2**63 被接受并正常执行。"""
    result = await sys_op.code().execute_code("print('hi')", timeout=2**63)
    assert result.code == 0, f"expected code=0, got {result.code}: {result.message}"
    assert result.data.exit_code == 0
    assert "hi" in result.data.stdout


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_007",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_049_007(sys_op: Any) -> None:
    """PYBIND-049 异常：u64 timeout=2**64 溢出，抛 OverflowError。"""
    with pytest.raises(OverflowError, match="too big"):
        await sys_op.code().execute_code("print('hi')", timeout=2**64)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_008",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_049_008(rust: Any) -> None:
    """PYBIND-049 边界：3 元素 prompt_template 列表被接受。"""
    config = rust.ReActAgentConfig().configure_prompt_template([{}] * 3)
    assert isinstance(config, rust.ReActAgentConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_009",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_049_009(rust: Any) -> None:
    """PYBIND-049 边界：10 元素 prompt_template 列表被接受。"""
    config = rust.ReActAgentConfig().configure_prompt_template([{}] * 10)
    assert isinstance(config, rust.ReActAgentConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_010",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_049_010(rust: Any) -> None:
    """PYBIND-049 边界：3 键 input_params dict 被接受。"""
    card = rust.ToolCard("t", "t", "d", {"a": 1, "b": 2, "c": 3})
    assert isinstance(card, rust.ToolCard)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_011",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_049_011(rust: Any) -> None:
    """PYBIND-049 边界：10 键 input_params dict 被接受。"""
    params = {f"k{index}": index for index in range(10)}
    card = rust.ToolCard("t", "t", "d", params)
    assert isinstance(card, rust.ToolCard)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_012",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_049_012(rust: Any) -> None:
    """PYBIND-049 边界：McpClient.connect 接受 retry_times/timeout 关键字。"""
    client = rust.McpClient(_mcp_config())
    try:
        ok = client.connect(retry_times=0, timeout=10.0)
    finally:
        client.disconnect(10.0)
    assert isinstance(ok, bool)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_013",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_049_013(rust: Any) -> None:
    """PYBIND-049 边界：McpClient.disconnect 接受 timeout 关键字。"""
    ok = rust.McpClient(_mcp_config()).disconnect(timeout=1.0)
    assert isinstance(ok, bool)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_014",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_049_014(rust: Any) -> None:
    """PYBIND-049 边界：custom_headers None 与缺省均可构造（known-gap）。"""
    explicit_none = rust.ModelClientConfig("OpenAI", "k", "https://x", False, None)
    omitted = rust.ModelClientConfig("OpenAI", "k", "https://x")
    assert isinstance(explicit_none, rust.ModelClientConfig)
    assert isinstance(omitted, rust.ModelClientConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_015",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_049_015(rust: Any) -> None:
    """PYBIND-049 边界：max_tokens None 与缺省均可构造（known-gap）。"""
    explicit_none = rust.ModelRequestConfig("m", max_tokens=None)
    omitted = rust.ModelRequestConfig("m")
    assert isinstance(explicit_none, rust.ModelRequestConfig)
    assert isinstance(omitted, rust.ModelRequestConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_016",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_049_016(rust: Any) -> None:
    """PYBIND-049 边界：work_config None 与缺省均可构造（known-gap）。"""
    explicit_none = rust.SysOperationCard(work_config=None)
    omitted = rust.SysOperationCard()
    assert isinstance(explicit_none, rust.SysOperationCard)
    assert isinstance(omitted, rust.SysOperationCard)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_049_017",
    testpoint_ref="TP-IF-049",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_049_017(rust: Any) -> None:
    """PYBIND-049 正常：RunnerConfig.checkpointer_config None 与缺省均落 None。"""
    explicit_none = rust.RunnerConfig(checkpointer_config=None)
    omitted = rust.RunnerConfig()
    assert explicit_none.checkpointer_config is None
    assert omitted.checkpointer_config is None
