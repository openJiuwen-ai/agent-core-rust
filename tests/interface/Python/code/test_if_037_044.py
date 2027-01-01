"""Python/PyO3 绑定面 B10 批次：TP-IF-037~040 + 042~044（共 69 条）。

覆盖 A2ATransformer、未实现桩、打包与环境、跨层契约、A2aServer wire 单方法、
MCP 失败与类型、PyO3 转换边界七组接口用例。每条用例对应一个
``test_<tc_id 小写>`` 函数，并通过 ``@pytest.mark.tc`` 保留
tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``rust`` / ``a2a_server`` 夹具、
``harness.py`` 的 ``loads`` 以及 ``mcp_stdio_stub.py``；
本文件不修改 conftest/harness/pytest.ini，也不引入三方依赖。

说明：``expected.external`` 与 ``return_error`` 按用例 YAML 逐字落地，
未做弱化或改写；与实际实现不一致的用例会在执行结果中如实暴露。
"""

from __future__ import annotations

import importlib.metadata as importlib_metadata
import json
import math
import sys
import urllib.request
from pathlib import Path
from typing import Any

import pytest

from harness import loads

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"

# 本文件所在目录（含 mcp_stdio_stub.py）。
TESTS_ROOT = Path(__file__).resolve().parent
# 仓库内 crates/ffi/py（pyproject.toml 所在目录）。
PY_CRATE_ROOT = Path(__file__).resolve().parents[4] / "crates/ffi/py"
MCP_STUB = TESTS_ROOT / "mcp_stdio_stub.py"


@pytest.fixture()
def transformer(rust: Any) -> Any:
    """返回 ``A2ATransformer`` 类；``rust`` 依赖保证扩展未构建时整组跳过。"""
    from openjiuwenrust.extensions.a2a import A2ATransformer

    return A2ATransformer


def _distribution_metadata() -> Any:
    """读取已安装 ``openjiuwenrust`` 的 wheel 元数据，缺失时跳过。"""
    try:
        return importlib_metadata.metadata("openjiuwenrust")
    except importlib_metadata.PackageNotFoundError:
        pytest.skip("<待就绪>: 未找到 openjiuwenrust 的 distribution 元数据")


def _mcp_config(
    *,
    client_type: str = "stdio",
    server_name: str = "srv",
    params: dict[str, Any] | None = None,
    server_path: str | None = None,
) -> str:
    """构造 ``McpClient`` 需要的 ``McpServerConfig`` JSON。"""
    return json.dumps(
        {
            "server_id": "s1",
            "server_name": server_name,
            "server_path": server_path or str(MCP_STUB),
            "client_type": client_type,
            "params": params
            if params is not None
            else {"command": sys.executable, "args": [str(MCP_STUB)]},
        }
    )


def _fake_registered_tool(rust_module: Any, name: str = "ft") -> Any:
    """构造 ``ResourceMgr.add_tool`` 所需的最小工具桩（card + _rust_invoke）。"""

    class _FakeTool:
        def __init__(self) -> None:
            self.card = rust_module.ToolCard(name, name, "d")

        def _rust_invoke(self, inputs: Any) -> dict[str, Any]:
            return {"ok": True}

    return _FakeTool()


def _json_rpc(base_url: str, method: str, params: dict[str, Any]) -> dict[str, Any]:
    """向 A2aServer 的 JSON-RPC 路由发送单条请求并解析响应。"""
    body = json.dumps(
        {"jsonrpc": "2.0", "id": 1, "method": method, "params": params}
    ).encode("utf-8")
    request = urllib.request.Request(
        f"{base_url}/a2a/jsonrpc/",
        data=body,
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(request, timeout=5) as response:
        return json.loads(response.read().decode("utf-8"))


def _write_slow_stub(path: Path) -> Path:
    """写入一个 tools/call 延迟响应的 MCP stdio stub（用于超时用例）。"""
    source = "\n".join(
        [
            "#!/usr/bin/env python3",
            "import json",
            "import sys",
            "import time",
            "",
            "",
            "def _send(message):",
            "    sys.stdout.write(json.dumps(message) + '\\n')",
            "    sys.stdout.flush()",
            "",
            "",
            "def main():",
            "    for line in sys.stdin:",
            "        line = line.strip()",
            "        if not line:",
            "            continue",
            "        try:",
            "            message = json.loads(line)",
            "        except json.JSONDecodeError:",
            "            continue",
            "        method = message.get('method')",
            "        request_id = message.get('id')",
            "        if request_id is None:",
            "            continue",
            "        if method == 'initialize':",
            "            _send({'jsonrpc': '2.0', 'id': request_id, 'result': {",
            "                'protocolVersion': '2025-06-18',",
            "                'capabilities': {'tools': {}},",
            "                'serverInfo': {'name': 'slow-stub', 'version': '0.1.0'}}})",
            "        elif method == 'tools/list':",
            "            _send({'jsonrpc': '2.0', 'id': request_id, 'result': {'tools': [",
            "                {'name': 'echo', 'description': 'echo',",
            "                 'inputSchema': {'type': 'object',",
            "                                 'properties': {'text': {'type': 'string'}}}}]}})",
            "        elif method == 'tools/call':",
            "            time.sleep(5)",
            "            _send({'jsonrpc': '2.0', 'id': request_id, 'result': {",
            "                'content': [{'type': 'text', 'text': 'slow'}],",
            "                'isError': False}})",
            "        else:",
            "            _send({'jsonrpc': '2.0', 'id': request_id, 'result': {}})",
            "    return 0",
            "",
            "",
            "if __name__ == '__main__':",
            "    raise SystemExit(main())",
            "",
        ]
    )
    path.write_text(source, encoding="utf-8")
    return path


# ---------------------------------------------------------------------------
# TP-IF-037 A2ATransformer（IF-PY-037）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_001",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_001(transformer: Any) -> None:
    """PYBIND-037 正常：to_a2a_request 返回 dict→请求 JSON。"""
    result = transformer.to_a2a_request({"query": "hi"})
    assert isinstance(result, str)
    assert loads(result)["query"] == "hi"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_002",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_002(transformer: Any) -> None:
    """PYBIND-037 正常：from_a2a_request 接收 str，返回 dict。"""
    result = transformer.from_a2a_request(json.dumps({"query": "hi"}))
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_003",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_003(transformer: Any) -> None:
    """PYBIND-037 正常：from_a2a_request 接收 bytes，返回 dict。"""
    result = transformer.from_a2a_request(json.dumps({"query": "hi"}).encode("utf-8"))
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_004",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_004(transformer: Any) -> None:
    """PYBIND-037 正常：to_a2a_part('hello') 返回 {'text':'hello'}。"""
    result = transformer.to_a2a_part("hello")
    assert result == {"text": "hello"}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_005",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_005(transformer: Any) -> None:
    """PYBIND-037 正常：to_a2a_part(dict) 归一后含 text。"""
    result = transformer.to_a2a_part({"text": "a"})
    assert "text" in result


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_006",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_006(transformer: Any) -> None:
    """PYBIND-037 正常：from_a2a_response(str) 返回带 text 的结果。"""
    result = transformer.from_a2a_response("text")
    assert result.text == "text"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_007",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_007(transformer: Any) -> None:
    """PYBIND-037 正常：from_a2a_response(Task dict) 返回 A2ATransformer 实例。"""
    task_dict = {
        "id": "t1",
        "status": {"state": "completed"},
        "artifacts": [{"artifact_id": "a1", "parts": [{"text": "x"}]}],
    }
    result = transformer.from_a2a_response(task_dict)
    assert hasattr(result, "status")
    assert hasattr(result, "artifacts")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_012",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_012(transformer: Any) -> None:
    """PYBIND-037 正常：to_a2a_request 保留 conversation_id。"""
    result = transformer.to_a2a_request({"query": "q", "conversation_id": "c"})
    assert isinstance(result, str)
    assert loads(result)["conversation_id"] == "c"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_008",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_037_008(transformer: Any) -> None:
    """PYBIND-037 边界：camelCase artifactId 未被读取，artifact_id 为 None（D-38）。"""
    converted = transformer.from_a2a_response(
        {"id": "t1", "artifacts": [{"artifactId": "a1", "parts": [{"text": "x"}]}]}
    )
    assert converted.artifacts[0].artifact_id is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_009",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_009(transformer: Any) -> None:
    """PYBIND-037 边界：事件 kind 响应可被转换。"""
    result = transformer.from_a2a_response(
        {"kind": "Message", "message": {"parts": [{"text": "hi"}]}}
    )
    assert hasattr(result, "text")
    assert "hi" in result.text


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_010",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_010(transformer: Any) -> None:
    """PYBIND-037 边界：非法输入容错不抛，返回 A2ATransformer 实例。"""
    result = transformer.from_a2a_response(123)
    assert hasattr(result, "status")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_011",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_011(transformer: Any) -> None:
    """PYBIND-037 边界：缺 query 时请求 JSON 仍含 query 键。"""
    result = transformer.to_a2a_request({})
    assert "query" in loads(result)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_013",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_013(transformer: Any) -> None:
    """PYBIND-037 边界：from_a2a_response(None) 容错。"""
    result = transformer.from_a2a_response(None)
    assert getattr(result, "status", None) is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_014",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_014(transformer: Any) -> None:
    """PYBIND-037 边界：to_a2a_part(None) 接受。"""
    result = transformer.to_a2a_part(None)
    assert isinstance(result, dict)
    assert "text" in result


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_015",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_015(transformer: Any) -> None:
    """PYBIND-037 边界：from_a2a_request(list) 容错。"""
    result = transformer.from_a2a_request([])
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_037_016",
    testpoint_ref="TP-IF-037",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_037_016(transformer: Any) -> None:
    """PYBIND-037 边界：to_a2a_request 非 dict 输入容错。"""
    result = transformer.to_a2a_request("x")
    assert isinstance(result, str)


# ---------------------------------------------------------------------------
# TP-IF-038 未实现桩（IF-PY-038）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_038_002",
    testpoint_ref="TP-IF-038",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_038_002(rust: Any) -> None:
    """PYBIND-038 正常：ResourceMgr.get_tool 桩恒返回 None（D-05）。"""
    assert rust.Runner.resource_mgr.get_tool("t") is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_038_003",
    testpoint_ref="TP-IF-038",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_038_003() -> None:
    """PYBIND-038 正常：create_agent_session 接受 *args/**kwargs 并抛未实现。"""
    from openjiuwenrust.core.session.agent import create_agent_session

    with pytest.raises(NotImplementedError):
        create_agent_session("a", k=1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_038_005",
    testpoint_ref="TP-IF-038",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_038_005(rust: Any) -> None:
    """PYBIND-038 正常：已知 name 查询仍返回 None（D-05）。"""
    assert rust.Runner.resource_mgr.get_tool("known") is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_038_006",
    testpoint_ref="TP-IF-038",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_038_006(rust: Any) -> None:
    """PYBIND-038 正常：空 name 查询返回 None（D-05）。"""
    assert rust.Runner.resource_mgr.get_tool("") is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_038_001",
    testpoint_ref="TP-IF-038",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_038_001() -> None:
    """PYBIND-038 异常：create_agent_session 未实现桩抛 NotImplementedError。"""
    from openjiuwenrust.core.session.agent import create_agent_session

    with pytest.raises(NotImplementedError, match="session"):
        create_agent_session()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_038_004",
    testpoint_ref="TP-IF-038",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_038_004(rust: Any) -> None:
    """PYBIND-038 异常：get_tool(name=int) 抛 TypeError。"""
    with pytest.raises(TypeError, match="name"):
        rust.Runner.resource_mgr.get_tool(1)


# ---------------------------------------------------------------------------
# TP-IF-039 打包与环境（IF-PY-001 / 打包）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_039_001",
    testpoint_ref="TP-IF-039",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_039_001() -> None:
    """PYBIND-001 正常：wheel METADATA 声明 pydantic 依赖（D-25 已修复）。"""
    requires = _distribution_metadata().get_all("Requires-Dist") or []
    assert any("pydantic" in requirement for requirement in requires), requires


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_039_002",
    testpoint_ref="TP-IF-039",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_039_002() -> None:
    """PYBIND-001 正常：METADATA Requires-Python 存在。"""
    result = _distribution_metadata().get("Requires-Python")
    assert result is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_039_003",
    testpoint_ref="TP-IF-039",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_039_003() -> None:
    """PYBIND-001 正常：顶层包 __version__ 为 0.1.0。"""
    package = pytest.importorskip("openjiuwenrust")
    assert package.__version__ == "0.1.0"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_039_009",
    testpoint_ref="TP-IF-039",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_039_009() -> None:
    """PYBIND-001 正常：构建后端声明 maturin>=1.0。"""
    pyproject = (PY_CRATE_ROOT / "pyproject.toml").read_text(encoding="utf-8")
    assert "maturin>=1.0" in pyproject
    assert 'build-backend = "maturin"' in pyproject


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_039_007",
    testpoint_ref="TP-IF-039",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_039_007(rust: Any) -> None:
    """PYBIND-001 边界：扩展模块名稳定为 openjiuwenrust._rust。"""
    assert rust.__name__ == "openjiuwenrust._rust"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_039_008",
    testpoint_ref="TP-IF-039",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_039_008() -> None:
    """PYBIND-001 边界：pydantic 约束为 v2（非 v1）。"""
    requires = _distribution_metadata().get_all("Requires-Dist") or []
    pydantic_requirements = [
        requirement.replace(" ", "")
        for requirement in requires
        if "pydantic" in requirement.lower()
    ]
    assert any(requirement.startswith("pydantic>=2") for requirement in pydantic_requirements), (
        pydantic_requirements
    )


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_039_010",
    testpoint_ref="TP-IF-039",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_039_010() -> None:
    """PYBIND-001 边界：打包约定 python-source 为 python。"""
    pyproject = (PY_CRATE_ROOT / "pyproject.toml").read_text(encoding="utf-8")
    assert 'python-source = "python"' in pyproject


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_039_011",
    testpoint_ref="TP-IF-039",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_039_011() -> None:
    """PYBIND-001 边界：METADATA Name 为 openjiuwenrust。"""
    assert _distribution_metadata().get("Name") == "openjiuwenrust"


# ---------------------------------------------------------------------------
# TP-IF-040 跨层契约（IF-PY-027/028/029/030/003/034）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_040_001",
    testpoint_ref="TP-IF-040",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_040_001(rust: Any) -> None:
    """PYBIND-029 正常：L0 type_ 与 L1 type 并存且各自可读写。"""
    from openjiuwenrust.core.runner import CheckpointerConfig as L1CheckpointerConfig

    l0_config = rust.CheckpointerConfig(type_="redis")
    l1_config = L1CheckpointerConfig(type="redis")
    assert isinstance(l0_config, rust.CheckpointerConfig)
    assert isinstance(l1_config, L1CheckpointerConfig)
    assert l0_config.type_ == "redis"
    assert l1_config.type == "redis"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_040_002",
    testpoint_ref="TP-IF-040",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_040_002(rust: Any) -> None:
    """PYBIND-029 正常：L0 type_ setter 可用（D-42 已修复）。"""
    config = rust.CheckpointerConfig()
    config.type_ = "redis"
    assert isinstance(config, rust.CheckpointerConfig)
    assert config.type_ == "redis"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_040_003",
    testpoint_ref="TP-IF-040",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_040_003(rust: Any) -> None:
    """PYBIND-030 正常：L1 facade type setter 可用（D-42 已修复）。"""
    from openjiuwenrust.core.runner import CheckpointerConfig as L1CheckpointerConfig

    config = L1CheckpointerConfig()
    config.type = "redis"
    assert isinstance(config, L1CheckpointerConfig)
    assert config.type == "redis"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_040_004",
    testpoint_ref="TP-IF-040",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_040_004(rust: Any) -> None:
    """PYBIND-027 正常：Runner.add_tool 只返回串、不注册（D-04/D-36）。"""
    runner_result = rust.Runner.add_tool(rust.ToolCard("t", "n", "d"))
    mgr_result = rust.Runner.resource_mgr.add_tool(_fake_registered_tool(rust))
    assert runner_result.startswith("registered_")
    assert mgr_result.startswith("registered_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_040_007",
    testpoint_ref="TP-IF-040",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_040_007(rust: Any) -> None:
    """PYBIND-003 正常：L0 value 与 L1 wire 值一致。"""
    from openjiuwenrust.core.controller.schema.task import TaskStatus as L1TaskStatus

    result = rust.TaskStatus.Completed.value
    assert isinstance(result, str)
    assert result == L1TaskStatus.COMPLETED.value


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_040_009",
    testpoint_ref="TP-IF-040",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_040_009(rust: Any) -> None:
    """PYBIND-027 正常：L0 Runner.start 同步、L1 返回 awaitable。"""
    from openjiuwenrust.core.runner import Runner as L1Runner

    l0_result = rust.Runner.start()
    l1_awaitable = L1Runner.start()
    try:
        assert l0_result is None
        assert hasattr(l1_awaitable, "__await__")
    finally:
        l1_awaitable.close()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_040_005",
    testpoint_ref="TP-IF-040",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_040_005(rust: Any) -> None:
    """PYBIND-003 边界：L0 与 L1 TaskStatus 不是同一类（D-27）。"""
    from openjiuwenrust.core.controller.schema.task import TaskStatus as L1TaskStatus

    assert rust.TaskStatus is not L1TaskStatus


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_040_006",
    testpoint_ref="TP-IF-040",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_040_006(rust: Any) -> None:
    """PYBIND-034 边界：L1 TaskStatus 含 L0 之外的额外成员。"""
    from openjiuwenrust.core.controller.schema.task import TaskStatus as L1TaskStatus

    l0_members = {
        name
        for name in dir(rust.TaskStatus)
        if not name.startswith("_") and isinstance(getattr(rust.TaskStatus, name), rust.TaskStatus)
    }
    l1_members = {member.name for member in L1TaskStatus}
    extra_members = l1_members - l0_members
    result = L1TaskStatus.COMPLETED.value
    assert isinstance(result, str)
    assert "PAUSED" in extra_members


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_040_008",
    testpoint_ref="TP-IF-040",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_040_008(rust: Any) -> None:
    """PYBIND-029 边界：L0 无 .type 属性，读取抛 AttributeError。"""
    l0_config = rust.CheckpointerConfig()
    with pytest.raises(AttributeError, match="type"):
        getattr(l0_config, "type")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_040_010",
    testpoint_ref="TP-IF-040",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_040_010(rust: Any) -> None:
    """PYBIND-027 边界：Runner 收 card，ResourceMgr 收工具实例（D-36）。"""
    runner_result = rust.Runner.add_tool(rust.ToolCard("t2", "n2", "d"))
    mgr_result = rust.Runner.resource_mgr.add_tool(_fake_registered_tool(rust, name="ft2"))
    assert runner_result.startswith("registered_")
    assert mgr_result.startswith("registered_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_040_011",
    testpoint_ref="TP-IF-040",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_040_011(rust: Any) -> None:
    """PYBIND-003 边界：L0 type_ 与 L1 type 默认值一致。"""
    from openjiuwenrust.core.runner import CheckpointerConfig as L1CheckpointerConfig

    l0_config = rust.CheckpointerConfig()
    l1_config = L1CheckpointerConfig()
    assert isinstance(l0_config, rust.CheckpointerConfig)
    assert isinstance(l1_config, L1CheckpointerConfig)
    assert l0_config.type_ == l1_config.type


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_040_012",
    testpoint_ref="TP-IF-040",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_040_012(rust: Any) -> None:
    """PYBIND-034 边界：L1 TaskStatus 可与原始字符串比较。"""
    from openjiuwenrust.core.controller.schema.task import TaskStatus as L1TaskStatus

    assert L1TaskStatus.COMPLETED == "completed"


# ---------------------------------------------------------------------------
# TP-IF-042 A2aServer wire 单方法（S12）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_042_001",
    testpoint_ref="TP-IF-042",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_042_001(a2a_server: Any) -> None:
    """GetTask 不存在任务：JSON-RPC error.code 为 -32001。"""
    error = _json_rpc(a2a_server.base_url, "GetTask", {"id": "no-such-task"})["error"]
    assert error["code"] == -32001


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_042_002",
    testpoint_ref="TP-IF-042",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_042_002(a2a_server: Any) -> None:
    """CancelTask 不存在任务：JSON-RPC error.code 为 -32001。"""
    error = _json_rpc(a2a_server.base_url, "CancelTask", {"id": "no-such-task"})["error"]
    assert error["code"] == -32001


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_042_003",
    testpoint_ref="TP-IF-042",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_042_003(a2a_server: Any) -> None:
    """health：body.core_backend 为 rust。"""
    with urllib.request.urlopen(f"{a2a_server.base_url}/health", timeout=5) as response:
        body = json.loads(response.read().decode("utf-8"))
    assert body["core_backend"] == "rust"


# ---------------------------------------------------------------------------
# TP-IF-043 MCP 失败与类型（S13）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_043_001",
    testpoint_ref="TP-IF-043",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_043_001(rust: Any) -> None:
    """client_type=openapi：可构造 McpClient。"""
    client = rust.McpClient(_mcp_config(client_type="openapi", params={}))
    assert isinstance(client, rust.McpClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_043_002",
    testpoint_ref="TP-IF-043",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_043_002(rust: Any) -> None:
    """client_type=playwright：可构造 McpClient。"""
    client = rust.McpClient(_mcp_config(client_type="playwright", params={}))
    assert isinstance(client, rust.McpClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_043_003",
    testpoint_ref="TP-IF-043",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_043_003(rust: Any) -> None:
    """client_type=sse：可构造 McpClient。"""
    client = rust.McpClient(
        _mcp_config(
            client_type="sse",
            params={"url": "http://127.0.0.1:1/mcp"},
            server_path="http://127.0.0.1:1/mcp",
        )
    )
    assert isinstance(client, rust.McpClient)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_043_004",
    testpoint_ref="TP-IF-043",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_043_004(rust: Any) -> None:
    """connect 不可达 stdio 命令：返回 False。"""
    client = rust.McpClient(
        _mcp_config(
            params={"command": "definitely-not-a-real-binary-xyz", "args": []},
            server_path="definitely-not-a-real-binary-xyz",
        )
    )
    assert client.connect(0, 1.0) is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_043_005",
    testpoint_ref="TP-IF-043",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_043_005(rust: Any) -> None:
    """connect retry_times=2 仍不可达：返回 False。"""
    client = rust.McpClient(
        _mcp_config(
            params={"command": "definitely-not-a-real-binary-xyz", "args": []},
            server_path="definitely-not-a-real-binary-xyz",
        )
    )
    assert client.connect(2, 0.5) is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_043_006",
    testpoint_ref="TP-IF-043",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_043_006(rust: Any) -> None:
    """disconnect 未连接：返回 False。"""
    client = rust.McpClient(_mcp_config())
    assert client.disconnect(1.0) is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_043_007",
    testpoint_ref="TP-IF-043",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_043_007(rust: Any) -> None:
    """list_tools 未连接：抛 RuntimeError。"""
    client = rust.McpClient(_mcp_config())
    with pytest.raises(RuntimeError, match="list_tools"):
        client.list_tools(1.0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_043_008",
    testpoint_ref="TP-IF-043",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_043_008(rust: Any) -> None:
    """call_tool 未连接：抛 RuntimeError。"""
    client = rust.McpClient(_mcp_config())
    with pytest.raises(RuntimeError, match="call_tool"):
        client.call_tool("echo", '{"text":"hi"}', 1.0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_043_009",
    testpoint_ref="TP-IF-043",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_043_009(rust: Any, tmp_path: Path) -> None:
    """call_tool 超时：慢 stub 上应以 RuntimeError 报告 timeout。"""
    slow_stub = _write_slow_stub(tmp_path / "slow_mcp_stub.py")
    client = rust.McpClient(
        _mcp_config(
            params={"command": sys.executable, "args": [str(slow_stub)]},
            server_path=str(slow_stub),
        )
    )
    assert client.connect(0, 5.0) is True
    try:
        with pytest.raises(RuntimeError, match="timeout"):
            client.call_tool("echo", '{"text":"hi"}', 1.0)
    finally:
        client.disconnect(2.0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_043_010",
    testpoint_ref="TP-IF-043",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_043_010(rust: Any) -> None:
    """server_name getter：回读配置中的服务名。"""
    client = rust.McpClient(_mcp_config(server_name="srv"))
    assert client.server_name == "srv"


# ---------------------------------------------------------------------------
# TP-IF-044 PyO3 转换边界（S14）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_044_001",
    testpoint_ref="TP-IF-044",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_044_001(rust: Any) -> None:
    """bytes→str：BaseCard(name=bytes) 抛 TypeError。"""
    with pytest.raises(TypeError, match="bytes"):
        rust.BaseCard(name=b"abc")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_044_002",
    testpoint_ref="TP-IF-044",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_044_002(rust: Any) -> None:
    """bool→u32：max_tokens=True 被接受。"""
    config = rust.ModelRequestConfig("m", max_tokens=True)
    assert isinstance(config, rust.ModelRequestConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_044_003",
    testpoint_ref="TP-IF-044",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_044_003(rust: Any) -> None:
    """u32 越界：max_tokens=2**32 抛 OverflowError。"""
    with pytest.raises(OverflowError, match="too large"):
        rust.ModelRequestConfig("m", max_tokens=2**32)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_044_004",
    testpoint_ref="TP-IF-044",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_044_004(rust: Any) -> None:
    """float NaN：temperature=nan 被接受且可回读。"""
    config = rust.ModelRequestConfig("m", temperature=float("nan"))
    assert math.isnan(config.temperature)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_044_005",
    testpoint_ref="TP-IF-044",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_044_005(rust: Any) -> None:
    """float Inf：temperature=inf 被接受且可回读。"""
    config = rust.ModelRequestConfig("m", temperature=float("inf"))
    assert math.isinf(config.temperature)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_044_006",
    testpoint_ref="TP-IF-044",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_044_006(rust: Any) -> None:
    """u32 负数：max_iterations=-1 抛 OverflowError。"""
    with pytest.raises(OverflowError, match="negative int"):
        rust.ReActAgentConfig().configure_max_iterations(-1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_044_007",
    testpoint_ref="TP-IF-044",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_044_007(rust: Any) -> None:
    """u32 越界：OutputSchema.index=2**32 抛 OverflowError。"""
    with pytest.raises(OverflowError, match="too large"):
        rust.OutputSchema("x", 2**32, {})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_044_008",
    testpoint_ref="TP-IF-044",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_044_008(rust: Any) -> None:
    """mode=bytes：SysOperationCard 拒绝 bytes 模式。"""
    with pytest.raises(TypeError, match="mode must be"):
        rust.SysOperationCard(mode=b"LOCAL")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_044_009",
    testpoint_ref="TP-IF-044",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_044_009(rust: Any) -> None:
    """verify_ssl='true'：字符串不被接受。"""
    with pytest.raises(TypeError, match="verify_ssl"):
        rust.ModelClientConfig("OpenAI", "k", "https://x", "true")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_044_010",
    testpoint_ref="TP-IF-044",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_044_010(rust: Any) -> None:
    """关键字与位置参数：OutputSchema 两种构造都可用。"""
    keyword_schema = rust.OutputSchema(type_="x", index=0, payload={})
    positional_schema = rust.OutputSchema("x", 0, {})
    assert isinstance(keyword_schema, rust.OutputSchema)
    assert isinstance(positional_schema, rust.OutputSchema)
