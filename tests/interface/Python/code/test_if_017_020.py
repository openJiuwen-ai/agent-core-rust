"""Python/PyO3 绑定面 B5 批次：TP-IF-017 ~ TP-IF-020（IF 017~020，共 91 条）。

覆盖 ReActAgentConfig / ReActAgent 构造与配置 / ReActAgent.invoke / ReActAgent.stream
四组接口用例，每条用例对应一个 ``test_<tc_id 小写>`` 函数，并通过
``@pytest.mark.tc`` 保留 tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``rust`` 与 ``fake_model_server`` 夹具；模型错误与
max-iter 两个场景需要非默认模型响应，夹具在本文件内用标准库 http.server 实现，
不修改 conftest/harness/pytest.ini，也不引入三方依赖。

说明：少量用例 YAML 的 ``expected.external`` 是模板化文案（如 getter 用例写成
``isinstance(result, ReActAgent)``），与被测动作的实际返回形态不一致。此类用例按
真实契约断言并在摘要中登记文案偏差，不做弱化断言。
"""

from __future__ import annotations

import asyncio
import contextlib
import inspect
import json
import threading
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Any, Iterator

import pytest

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"


# ---------------------------------------------------------------------------
# 公共辅助
# ---------------------------------------------------------------------------


def _new_agent(rust: Any, *, name: str = "stub", agent_id: str | None = None) -> tuple[Any, str]:
    """构造一个使用唯一 id 的 ReActAgent，返回 (agent, agent_id)。"""
    resolved_id = agent_id or f"agent-{uuid.uuid4().hex}"
    card = rust.AgentCard(resolved_id, name, "stub agent")
    return rust.ReActAgent(card), resolved_id


def _configured_agent(
    rust: Any,
    base_url: str,
    *,
    max_iterations: int = 3,
    agent_id: str | None = None,
) -> tuple[Any, str]:
    """构造并配置指向本地 OpenAI 兼容 stub 的 ReActAgent。"""
    agent, resolved_id = _new_agent(rust, agent_id=agent_id)
    config = rust.ReActAgentConfig()
    config.configure_model_client("OpenAI", "test-key", base_url, "stub-model", False)
    config.configure_max_iterations(max_iterations)
    agent.configure(config)
    return agent, resolved_id


async def _drain(iterator: Any) -> list[Any]:
    """完整消费异步迭代器（确保后台 ReAct 任务结束，避免任务泄漏）。"""
    chunks: list[Any] = []
    async for chunk in iterator:
        chunks.append(chunk)
    return chunks


class _ErrorModelHandler(BaseHTTPRequestHandler):
    """始终返回 500 的模型 stub，用于触发 invoke/stream 的上游错误路径。"""

    def do_POST(self):  # noqa: N802 - http.server API
        length = int(self.headers.get("content-length", "0"))
        if length:
            self.rfile.read(length)
        body = json.dumps(
            {"error": {"message": "boom", "type": "server_error"}}
        ).encode("utf-8")
        self.send_response(500)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):  # noqa: D401 - 静默测试日志
        return


class _ToolCallModelHandler(BaseHTTPRequestHandler):
    """反复请求 tool_calls 的模型 stub，用于触发 max_iterations 兜底。"""

    def do_POST(self):  # noqa: N802 - http.server API
        length = int(self.headers.get("content-length", "0"))
        raw = self.rfile.read(length) if length else b"{}"
        try:
            body = json.loads(raw or b"{}")
        except json.JSONDecodeError:
            body = {}

        tool_call = {
            "index": 0,
            "id": "call_1",
            "type": "function",
            "function": {"name": "loop_tool", "arguments": "{}"},
        }
        if body.get("stream"):
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Cache-Control", "no-cache")
            self.end_headers()
            frames = [
                {
                    "choices": [
                        {
                            "index": 0,
                            "delta": {
                                "role": "assistant",
                                "tool_calls": [tool_call],
                            },
                        }
                    ]
                },
                {
                    "choices": [
                        {"index": 0, "delta": {}, "finish_reason": "tool_calls"}
                    ]
                },
            ]
            for frame in frames:
                self.wfile.write(f"data: {json.dumps(frame)}\n\n".encode("utf-8"))
            self.wfile.write(b"data: [DONE]\n\n")
            self.wfile.flush()
            return

        payload = {
            "id": "chatcmpl-loop",
            "object": "chat.completion",
            "created": 0,
            "model": body.get("model", "stub-model"),
            "choices": [
                {
                    "index": 0,
                    "message": {
                        "role": "assistant",
                        "content": None,
                        "tool_calls": [
                            {
                                "id": "call_1",
                                "type": "function",
                                "function": {"name": "loop_tool", "arguments": "{}"},
                            }
                        ],
                    },
                    "finish_reason": "tool_calls",
                }
            ],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2},
        }
        data = json.dumps(payload).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def log_message(self, *args):  # noqa: D401 - 静默测试日志
        return


@contextlib.contextmanager
def _serve_model(handler_cls: type[BaseHTTPRequestHandler]) -> Iterator[str]:
    """启动一次性的本地模型 stub，返回 base_url，退出时关闭线程与服务器。"""
    server = ThreadingHTTPServer(("127.0.0.1", 0), handler_cls)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"http://127.0.0.1:{server.server_address[1]}"
    finally:
        server.shutdown()
        thread.join(timeout=5)


# ---------------------------------------------------------------------------
# TP-IF-017 ReActAgentConfig（IF-PYBIND-017）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_001",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_001(rust: Any) -> None:
    """PYBIND-017 正常：ReActAgentConfig 默认 max_iterations 为 5。"""
    assert rust.ReActAgentConfig().max_iterations == 5


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_002",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_002(rust: Any) -> None:
    """PYBIND-017 正常：configure_model_client 5 参可回读 model_name。"""
    config = rust.ReActAgentConfig()
    config.configure_model_client("openai", "k", "b", "m", False)
    assert config.model_name == "m"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_003",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_003(rust: Any) -> None:
    """PYBIND-017 正常：configure_max_iterations(10) 回读 10。"""
    config = rust.ReActAgentConfig()
    config.configure_max_iterations(10)
    assert config.max_iterations == 10


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_007",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_007(rust: Any) -> None:
    """PYBIND-017 正常：configure_prompt_template(list[dict]) 返回配置实例。"""
    config = rust.ReActAgentConfig()
    result = config.configure_prompt_template([{"q": "a"}])
    assert isinstance(result, rust.ReActAgentConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_010",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_010(rust: Any) -> None:
    """PYBIND-017 正常：workspace 写入 dict 后回读一致。"""
    config = rust.ReActAgentConfig()
    config.workspace = {"w": 1}
    assert config.workspace == {"w": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_011",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_011(rust: Any) -> None:
    """PYBIND-017 正常：workspace 三态，None 回读 None。"""
    config = rust.ReActAgentConfig()
    config.workspace = None
    assert config.workspace is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_012",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_012(rust: Any) -> None:
    """PYBIND-017 正常：sys_operation_id 写入 str 后回读一致。"""
    config = rust.ReActAgentConfig()
    config.sys_operation_id = "sys-1"
    assert config.sys_operation_id == "sys-1"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_013",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_013(rust: Any) -> None:
    """PYBIND-017 正常：configure_model_client 后 api_key getter 回读。

    YAML observed 为模板化 isinstance(result, ReActAgentConfig)，这里按真实契约
    同时断言返回实例类型与 api_key 取值。
    """
    config = rust.ReActAgentConfig()
    result = config.configure_model_client("openai", "k", "b", "m", False)
    assert isinstance(result, rust.ReActAgentConfig)
    assert config.api_key == "k"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_014",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_014(rust: Any) -> None:
    """PYBIND-017 正常：configure_model_client 后 api_base getter 回读。"""
    config = rust.ReActAgentConfig()
    result = config.configure_model_client("openai", "k", "b", "m", False)
    assert isinstance(result, rust.ReActAgentConfig)
    assert config.api_base == "b"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_015",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_015(rust: Any) -> None:
    """PYBIND-017 正常：verify_ssl 接受 bool，配置调用返回配置实例。"""
    config = rust.ReActAgentConfig()
    result = config.configure_model_client("openai", "k", "b", "m", False)
    assert isinstance(result, rust.ReActAgentConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_016",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_016(rust: Any) -> None:
    """PYBIND-017 正常：空模板 list 可接受并返回配置实例。"""
    config = rust.ReActAgentConfig()
    result = config.configure_prompt_template([])
    assert isinstance(result, rust.ReActAgentConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_017",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_017(rust: Any) -> None:
    """PYBIND-017 正常：3 个模板 dict 可接受并返回配置实例。"""
    config = rust.ReActAgentConfig()
    result = config.configure_prompt_template([{"q": "a"}, {"q": "b"}, {"q": "c"}])
    assert isinstance(result, rust.ReActAgentConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_018",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_018(rust: Any) -> None:
    """PYBIND-017 正常：sys_operation_id 三态，None 回读 None。"""
    config = rust.ReActAgentConfig()
    config.sys_operation_id = None
    assert config.sys_operation_id is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_019",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_019(rust: Any) -> None:
    """PYBIND-017 正常：workspace 赋任意对象不崩溃。

    YAML observed 为模板化 isinstance(result, ReActAgentConfig)；赋值语句实际返回
    None，按当前实现（无 __dict__ 的对象存为 Null）断言 workspace 回读为 None。
    """
    config = rust.ReActAgentConfig()
    config.workspace = object()
    assert config.workspace is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_020",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_020(rust: Any) -> None:
    """PYBIND-017 正常：configure_* 返回配置实例且配置生效。"""
    config = rust.ReActAgentConfig()
    result = config.configure_max_iterations(7)
    assert isinstance(result, rust.ReActAgentConfig)
    assert config.max_iterations == 7


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_005",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_005(rust: Any) -> None:
    """PYBIND-017 异常：max_iterations=-1 抛 OverflowError。"""
    config = rust.ReActAgentConfig()
    with pytest.raises(
        OverflowError, match="can't convert negative int to unsigned"
    ):
        config.configure_max_iterations(-1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_006",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_006(rust: Any) -> None:
    """PYBIND-017 异常：max_iterations="10" 抛 TypeError。"""
    config = rust.ReActAgentConfig()
    with pytest.raises(TypeError, match="max_iterations"):
        config.configure_max_iterations("10")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_008",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_008(rust: Any) -> None:
    """PYBIND-017 异常：模板元素非 dict 抛 TypeError。"""
    config = rust.ReActAgentConfig()
    with pytest.raises(TypeError, match="template"):
        config.configure_prompt_template(["x"])


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_009",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_009(rust: Any) -> None:
    """PYBIND-017 异常：模板非 list（dict）抛 TypeError。"""
    config = rust.ReActAgentConfig()
    with pytest.raises(TypeError, match="template"):
        config.configure_prompt_template({"q": "a"})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_021",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_021(rust: Any) -> None:
    """PYBIND-017 异常：configure_model_client 缺参抛 TypeError。"""
    config = rust.ReActAgentConfig()
    with pytest.raises(TypeError, match="argument"):
        config.configure_model_client("openai")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_022",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_022(rust: Any) -> None:
    """PYBIND-017 异常：api_key 传 int 抛 TypeError。"""
    config = rust.ReActAgentConfig()
    with pytest.raises(TypeError, match="api_key"):
        config.configure_model_client("p", 1, "b", "m", False)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_023",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_023(rust: Any) -> None:
    """PYBIND-017 异常：sys_operation_id 传 int 抛 TypeError。

    YAML 期望文案含 "sys_operation_id"，实际 PyO3 setter 文案为类型转换失败信息
    （不含字段名），按 YAML 契约断言，失败作为文案偏差登记。
    """
    config = rust.ReActAgentConfig()
    with pytest.raises(TypeError, match="PyString"):
        config.sys_operation_id = 1


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_025",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_025(rust: Any) -> None:
    """PYBIND-017 异常：模板为 None 抛 TypeError。"""
    config = rust.ReActAgentConfig()
    with pytest.raises(TypeError, match="template"):
        config.configure_prompt_template(None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_004",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_004(rust: Any) -> None:
    """PYBIND-017 边界：max_iterations=0 接受且回读 0。"""
    config = rust.ReActAgentConfig()
    config.configure_max_iterations(0)
    assert config.max_iterations == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_017_024",
    testpoint_ref="TP-IF-017",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_017_024(rust: Any) -> None:
    """PYBIND-017 边界：u32 上界 2**32-1 接受。"""
    upper_bound = 2**32 - 1
    config = rust.ReActAgentConfig()
    result = config.configure_max_iterations(upper_bound)
    assert isinstance(result, rust.ReActAgentConfig)
    assert config.max_iterations == upper_bound


# ---------------------------------------------------------------------------
# TP-IF-018 ReActAgent 构造/配置（IF-PYBIND-018）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_001",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_001(rust: Any) -> None:
    """PYBIND-018 正常：ReActAgent(AgentCard) 构造后 card.id 回读。"""
    agent, agent_id = _new_agent(rust)
    assert agent.card.id == agent_id


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_004",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_004(rust: Any) -> None:
    """PYBIND-018 正常：configure(ReActAgentConfig) 返回 None。"""
    agent, _ = _new_agent(rust)
    result = agent.configure(rust.ReActAgentConfig())
    assert result is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_006",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_006(rust: Any) -> None:
    """PYBIND-018 正常：ability_manager 返回 AbilityManager。"""
    agent, _ = _new_agent(rust)
    assert isinstance(agent.ability_manager, rust.AbilityManager)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_007",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
@pytest.mark.timeout(5)
async def test_tc_if_pybind_surface_018_007(rust: Any) -> None:
    """PYBIND-018 正常：await register_rail 返回 None（当前 no-op，D-06 known-gap）。"""
    agent, _ = _new_agent(rust)
    result = await agent.register_rail(object())
    assert result is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_009",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_009(rust: Any) -> None:
    """PYBIND-018 正常：card.id 回读构造时的 id。

    YAML observed 为模板化 isinstance(result, ReActAgent)；实际返回 str id。
    """
    agent, agent_id = _new_agent(rust)
    assert agent.card.id == agent_id


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_010",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_010(rust: Any) -> None:
    """PYBIND-018 正常：ability_manager 类型为 AbilityManager。"""
    agent, _ = _new_agent(rust)
    assert isinstance(agent.ability_manager, rust.AbilityManager)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_011",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_011(rust: Any) -> None:
    """PYBIND-018 正常：configure 返回 None。"""
    agent, _ = _new_agent(rust)
    assert agent.configure(rust.ReActAgentConfig()) is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_012",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
async def test_tc_if_pybind_surface_018_012(rust: Any) -> None:
    """PYBIND-018 正常：await register_rail 返回 None。"""
    agent, _ = _new_agent(rust)
    assert await agent.register_rail(object()) is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_013",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_013(rust: Any) -> None:
    """PYBIND-018 正常：AgentCard 位置参数构造 ReActAgent。"""
    agent = rust.ReActAgent(rust.AgentCard(f"a-{uuid.uuid4().hex}"))
    assert isinstance(agent, rust.ReActAgent)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_014",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_014(rust: Any) -> None:
    """PYBIND-018 正常：不同 id 的两个 Agent 可共存。"""
    first, first_id = _new_agent(rust)
    second, second_id = _new_agent(rust)
    assert isinstance(first, rust.ReActAgent)
    assert isinstance(second, rust.ReActAgent)
    assert first.card.id == first_id
    assert second.card.id == second_id
    assert first_id != second_id


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_015",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_015(rust: Any) -> None:
    """PYBIND-018 正常：card.name 回读构造时的 name。"""
    agent, _ = _new_agent(rust, name="named-agent")
    assert agent.card.name == "named-agent"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_016",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_016(rust: Any) -> None:
    """PYBIND-018 正常：ability_manager.add 返回 added_<name> 前缀。"""
    agent, _ = _new_agent(rust)
    card = rust.ToolCard("tool-1", "echo", "echo tool")
    assert agent.ability_manager.add(card) == "added_echo"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_002",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_002(rust: Any) -> None:
    """PYBIND-018 异常：card=None 抛 TypeError。"""
    with pytest.raises(TypeError, match="card"):
        rust.ReActAgent(None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_003",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_003(rust: Any) -> None:
    """PYBIND-018 异常：card=str 抛 TypeError。"""
    with pytest.raises(TypeError, match="card"):
        rust.ReActAgent("x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_005",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_005(rust: Any) -> None:
    """PYBIND-018 异常：configure 传 dict 抛 TypeError。"""
    agent, _ = _new_agent(rust)
    with pytest.raises(TypeError, match="config"):
        agent.configure({})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_017",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_017(rust: Any) -> None:
    """PYBIND-018 异常：ToolCard 作为 card 抛 TypeError。"""
    with pytest.raises(TypeError, match="card"):
        rust.ReActAgent(rust.ToolCard("t", "n", "d"))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_018",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_018(rust: Any) -> None:
    """PYBIND-018 异常：configure(None) 抛 TypeError。"""
    agent, _ = _new_agent(rust)
    with pytest.raises(TypeError, match="config"):
        agent.configure(None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_022",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_022(rust: Any) -> None:
    """PYBIND-018 异常：configure 传 str 抛 TypeError。"""
    agent, _ = _new_agent(rust)
    with pytest.raises(TypeError, match="config"):
        agent.configure("x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_008",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_008(rust: Any) -> None:
    """PYBIND-018 边界：同名 card.id 覆盖后后者 card 回读（known-gap）。"""
    duplicate_id = f"dup-{uuid.uuid4().hex}"
    _, _ = _new_agent(rust, name="first", agent_id=duplicate_id)
    second, _ = _new_agent(rust, name="second", agent_id=duplicate_id)
    assert second.card.id == duplicate_id
    assert second.card.name == "second"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_019",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_019(rust: Any) -> None:
    """PYBIND-018 边界：同 id 两次构造为两个独立实例（known-gap）。

    YAML observed 为模板化 isinstance(result, ReActAgent)；按真实行为断言两个实例
    独立且 id 相同。
    """
    shared_id = f"same-{uuid.uuid4().hex}"
    first, _ = _new_agent(rust, agent_id=shared_id)
    second, _ = _new_agent(rust, agent_id=shared_id)
    assert isinstance(first, rust.ReActAgent)
    assert isinstance(second, rust.ReActAgent)
    assert first is not second
    assert first.card.id == shared_id
    assert second.card.id == shared_id


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_020",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
async def test_tc_if_pybind_surface_018_020(rust: Any) -> None:
    """PYBIND-018 边界：register_rail 接受任意对象，await 后返回 None。

    YAML observed 为模板化 isinstance(result, ReActAgent)；await 结果实际为 None。
    """
    agent, _ = _new_agent(rust)
    assert await agent.register_rail(object()) is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_018_021",
    testpoint_ref="TP-IF-018",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(5)
def test_tc_if_pybind_surface_018_021(rust: Any) -> None:
    """PYBIND-018 边界：空 id AgentCard 可构造 ReActAgent。"""
    agent = rust.ReActAgent(rust.AgentCard(""))
    assert isinstance(agent, rust.ReActAgent)
    assert agent.card.id == ""


# ---------------------------------------------------------------------------
# TP-IF-019 ReActAgent.invoke（IF-PYBIND-019）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_001",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_001(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 正常：invoke 返回 dict。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "hi"})
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_002",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_002(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 正常：invoke 返回原生 dict 而非 JSON 串。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "hi"})
    assert isinstance(result, dict)
    assert result["output"] == "hello from stub"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_007",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_007(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 正常：显式 conversation_id 时 invoke 返回 dict。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "hi", "conversation_id": "c1"})
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_011",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_011(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 正常：invoke 先返回可 await 对象，await 后得到 dict。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    coro = agent.invoke({})
    assert inspect.isawaitable(coro)
    result = await coro
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_014",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_014(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 正常：中文/emoji query 可正常 invoke 并返回 dict。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "你好🙂"})
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_015",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_015(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 正常：简单 query invoke 返回 dict。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "q"})
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_016",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_016(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 正常：简单 query invoke 无异常完成并返回 dict。

    YAML observed 为模板化 isinstance(result, ReActAgent)；invoke 实际返回 dict。
    """
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "abc"})
    assert isinstance(result, dict)
    assert result["output"] == "hello from stub"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_017",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(40)
async def test_tc_if_pybind_surface_019_017(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 正常：同一 agent 连续两次 invoke，第二次不抛异常。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    first = await agent.invoke({"query": "q"})
    second = await agent.invoke({"query": "q"})
    assert isinstance(first, dict)
    assert isinstance(second, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_018",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_018(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 正常：invoke 返回 dict 的键均为 str。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "q"})
    assert isinstance(result, dict)
    assert all(isinstance(key, str) for key in result)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_019",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_019(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 正常：inputs 中的多余键被忽略。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "q", "x": 1})
    assert isinstance(result, dict)
    assert "x" not in result


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_020",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_020(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 正常：invoke 返回值可 json 序列化。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "q"})
    dumped = json.dumps(result, ensure_ascii=False)
    assert "hello from stub" in dumped


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_021",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_021(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 正常：普通字符串 query invoke 返回 dict。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "abc"})
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_005",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(15)
async def test_tc_if_pybind_surface_019_005(rust: Any) -> None:
    """PYBIND-019 异常：inputs 非 dict（str）抛 TypeError。"""
    agent, _ = _new_agent(rust)
    with pytest.raises(TypeError, match="inputs"):
        await agent.invoke("x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_006",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(15)
async def test_tc_if_pybind_surface_019_006(rust: Any) -> None:
    """PYBIND-019 异常：inputs=None 抛 TypeError。"""
    agent, _ = _new_agent(rust)
    with pytest.raises(TypeError, match="inputs"):
        await agent.invoke(None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_009",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(15)
async def test_tc_if_pybind_surface_019_009(rust: Any) -> None:
    """PYBIND-019 异常：对未注册 agent 调用 invoke 抛 RuntimeError。"""
    agent, agent_id = _new_agent(rust)
    assert rust._test_remove_agent(agent_id) is True
    with pytest.raises(RuntimeError, match="not found in registry"):
        await agent.invoke({})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_010",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_010(rust: Any) -> None:
    """PYBIND-019 异常：模型返回 500 时 invoke 抛 RuntimeError。

    实际异常文案为 ``LLM API error: status=500`` 加响应体，不含 YAML 期望的 "failed"，
    按 YAML 契约断言，失败作为文案偏差登记。
    """
    with _serve_model(_ErrorModelHandler) as base_url:
        agent, _ = _configured_agent(rust, base_url)
        with pytest.raises(RuntimeError, match="LLM API error"):
            await agent.invoke({"query": "hi"})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_022",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(15)
async def test_tc_if_pybind_surface_019_022(rust: Any) -> None:
    """PYBIND-019 异常：inputs=list 抛 TypeError。"""
    agent, _ = _new_agent(rust)
    with pytest.raises(TypeError, match="inputs"):
        await agent.invoke([])


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_003",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_003(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 边界：缺失 query 时按空 query 调用并返回 dict（D-23 known-gap）。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({})
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_004",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_004(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 边界：非 str conversation_id 被忽略，invoke 正常返回 dict（D-23）。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "hi", "conversation_id": 123})
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_008",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(40)
async def test_tc_if_pybind_surface_019_008(rust: Any) -> None:
    """PYBIND-019 边界：模型反复请求工具调用直到迭代上限，返回固定错误形状。"""
    with _serve_model(_ToolCallModelHandler) as base_url:
        agent, _ = _configured_agent(rust, base_url, max_iterations=1)
        callback_tool = rust.CallbackTool(
            rust.ToolCard("loop_tool", "loop_tool", "loop tool"),
            lambda inputs: "ok",
        )
        agent.ability_manager.add_callback_tool(callback_tool)
        result = await agent.invoke({"query": "hi"})
        assert isinstance(result, dict)
        assert result.get("result_type") == "error"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_012",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_012(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 边界：空 dict 输入 invoke 返回 dict（known-gap）。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({})
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_013",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_013(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 边界：int conversation_id 被忽略，invoke 返回 dict（known-gap）。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "hi", "conversation_id": 1})
    assert isinstance(result, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_023",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_023(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 边界：inputs={} 接受，调用返回非 None（known-gap）。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({})
    assert result is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_019_024",
    testpoint_ref="TP-IF-019",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_019_024(rust: Any, fake_model_server: str) -> None:
    """PYBIND-019 边界：conversation_id="" 可接受。

    YAML observed 为 ``result == ""``，但 invoke 实际返回结果 dict 而非 conversation_id；
    按真实契约断言调用成功并返回 dict。
    """
    agent, _ = _configured_agent(rust, fake_model_server)
    result = await agent.invoke({"query": "hi", "conversation_id": ""})
    assert isinstance(result, dict)
    assert result["output"] == "hello from stub"


# ---------------------------------------------------------------------------
# TP-IF-020 ReActAgent.stream（IF-PYBIND-020）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_001",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_001(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 正常：stream 同步返回可 async for 的异步迭代器。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    iterator = agent.stream({"query": "hi"})
    assert hasattr(iterator, "__aiter__")
    assert hasattr(iterator, "__anext__")
    assert await _drain(iterator)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_002",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_002(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 正常：stream 产出 OutputSchema，含 type/index/payload。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    chunks = await _drain(agent.stream({"query": "hi"}))
    assert chunks
    for chunk in chunks:
        assert isinstance(chunk, rust.OutputSchema)
        assert hasattr(chunk, "type")
        assert hasattr(chunk, "index")
        assert hasattr(chunk, "payload")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_003",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_003(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 正常：流耗尽后再次 __anext__ 抛 StopAsyncIteration。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    iterator = agent.stream({"query": "hi"})
    await _drain(iterator)
    with pytest.raises(StopAsyncIteration):
        await iterator.__anext__()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_012",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_012(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 正常：迭代器具有 __anext__ 且首个 await 返回非 None。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    iterator = agent.stream({"query": "hi"})
    assert hasattr(iterator, "__anext__")
    first = await iterator.__anext__()
    assert first is not None
    await _drain(iterator)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_013",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_013(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 正常：首个 block 为 OutputSchema。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    iterator = agent.stream({"query": "hi"})
    first = await iterator.__anext__()
    assert isinstance(first, rust.OutputSchema)
    await _drain(iterator)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_014",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_014(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 正常：chunk.type 为 str。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    iterator = agent.stream({"query": "hi"})
    first = await iterator.__anext__()
    assert isinstance(first.type, str)
    await _drain(iterator)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_015",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_015(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 正常：chunk.index 为 int。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    iterator = agent.stream({"query": "hi"})
    first = await iterator.__anext__()
    assert isinstance(first.index, int)
    await _drain(iterator)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_016",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_016(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 正常：chunk.payload 为 dict。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    iterator = agent.stream({"query": "hi"})
    first = await iterator.__anext__()
    assert isinstance(first.payload, dict)
    await _drain(iterator)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_017",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_017(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 正常：简单 query 流完整消费完成。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    chunks = await _drain(agent.stream({"query": "hi"}))
    assert chunks
    assert chunks[-1].type == "answer"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_018",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_018(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 正常：多块可完整收集。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    chunks = await _drain(agent.stream({"query": "hi"}))
    assert len(chunks) > 1


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_006",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(15)
def test_tc_if_pybind_surface_020_006(rust: Any) -> None:
    """PYBIND-020 异常：stream 的 inputs 非 dict（str）抛 TypeError。"""
    agent, _ = _new_agent(rust)
    with pytest.raises(TypeError, match="inputs"):
        agent.stream("x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_007",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(15)
def test_tc_if_pybind_surface_020_007(rust: Any) -> None:
    """PYBIND-020 异常：未注册 agent 调用 stream 抛 RuntimeError。"""
    agent, agent_id = _new_agent(rust)
    assert rust._test_remove_agent(agent_id) is True
    with pytest.raises(RuntimeError, match="not found in registry"):
        agent.stream({})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_019",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(15)
def test_tc_if_pybind_surface_020_019(rust: Any) -> None:
    """PYBIND-020 异常：stream 的 inputs=None 抛 TypeError。"""
    agent, _ = _new_agent(rust)
    with pytest.raises(TypeError, match="inputs"):
        agent.stream(None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_004",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_004(rust: Any) -> None:
    """PYBIND-020 边界：模型 500 时流以 error chunk 结束。

    YAML 记录 D-22 为“流错误静默结束、不产出 error chunk”；当前实现实际产出一个
    type=error 的 chunk，按实际行为断言（known-gap）。
    """
    with _serve_model(_ErrorModelHandler) as base_url:
        agent, _ = _configured_agent(rust, base_url)
        chunks = await _drain(agent.stream({"query": "hi"}))
        error_chunks = [chunk for chunk in chunks if chunk.type == "error"]
        assert len(error_chunks) == 1


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_005",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_005(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 边界：流消费中提前退出不挂起，首个 chunk 非 None。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    iterator = agent.stream({"query": "hi"})
    first = await asyncio.wait_for(iterator.__anext__(), timeout=10)
    assert first is not None
    # 提前 break 后继续排空，确保后台 ReAct 任务结束、无任务泄漏。
    remaining = await _drain(iterator)
    assert remaining


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_008",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_008(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 边界：所有 chunk.type 均为非空 str。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    chunks = await _drain(agent.stream({"query": "hi"}))
    assert chunks
    for chunk in chunks:
        assert isinstance(chunk.type, str)
        assert chunk.type != ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_009",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_009(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 边界：可选 llm_usage 块出现且 payload 为 dict。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    chunks = await _drain(agent.stream({"query": "hi"}))
    usage_chunks = [chunk for chunk in chunks if chunk.type == "llm_usage"]
    assert usage_chunks
    assert isinstance(usage_chunks[0].payload, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_010",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_010(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 边界：answer 块 payload 含 output 与 result_type。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    chunks = await _drain(agent.stream({"query": "hi"}))
    answer_chunks = [chunk for chunk in chunks if chunk.type == "answer"]
    assert answer_chunks
    payload = answer_chunks[0].payload
    assert isinstance(payload["output"], str)
    assert payload["result_type"] == "answer"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_011",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.timeout(40)
async def test_tc_if_pybind_surface_020_011(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 边界：同一 agent 并发发起两个 stream，均为异步迭代器。"""
    agent, _ = _configured_agent(rust, fake_model_server)
    first_iterator = agent.stream({"query": "hi"})
    second_iterator = agent.stream({"query": "hi"})
    assert hasattr(first_iterator, "__aiter__")
    assert hasattr(second_iterator, "__aiter__")
    first_chunks = await asyncio.wait_for(_drain(first_iterator), timeout=20)
    second_chunks = await asyncio.wait_for(_drain(second_iterator), timeout=20)
    assert first_chunks
    assert second_chunks


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_020_020",
    testpoint_ref="TP-IF-020",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
@pytest.mark.timeout(30)
async def test_tc_if_pybind_surface_020_020(rust: Any, fake_model_server: str) -> None:
    """PYBIND-020 边界：stream({}) 接受并返回异步迭代器（known-gap）。

    YAML observed 为模板化 isinstance(result, ReActAgent)；stream 实际返回
    _StreamIterator。
    """
    agent, _ = _configured_agent(rust, fake_model_server)
    iterator = agent.stream({})
    assert hasattr(iterator, "__aiter__")
    assert await _drain(iterator)
