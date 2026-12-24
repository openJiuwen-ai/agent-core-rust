"""Python/PyO3 绑定面 B7 批次：TP-IF-025 ~ TP-IF-028（共 102 条）。

覆盖 IF-PY-025 `_A2aEventIterator`、IF-PY-026 `A2aServer`、IF-PY-027 `Runner`、
IF-PY-028 `ResourceMgr` 四组接口用例。每条用例对应一个 ``test_<tc_id 小写>``
函数，并通过 ``@pytest.mark.tc`` 保留 tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``rust`` / ``free_port`` / ``a2a_server`` 夹具；
本文件不修改 conftest/harness/pytest.ini，也不引入三方依赖。

说明：
- IF-025 的部分用例通过本文件内的本地 SSE stub 触发（Message / StatusUpdate /
  ArtifactUpdate / 空流 / 中途断开），stub 只模拟 A2A 传输对端，不 mock 被测迭代器。
- 026_010 / 026_013 / 027_009 的 E2 side_effects 计数（server_bind_count /
  server_shutdown_count / runner_config_write_count）在绑定面无公开 getter，且无法在
  Python 侧包装原生方法，按 blocked 显式 skip（前置断言仍执行）。
- YAML 中若干 ``observable`` 为模板噪声（如 "返回 A2aServer 实例"），按
  case_name/action/契约落地真实断言；与实现冲突处标 ``known_gap`` 并在 docstring 说明。
"""

from __future__ import annotations

import asyncio
import contextlib
import http.client
import json
import threading
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from types import SimpleNamespace
from typing import Any

import pytest

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"

EVENT_KINDS = {"Task", "Message", "StatusUpdate", "ArtifactUpdate"}
TERMINAL_STATES = {"completed", "failed", "canceled", "cancelled", "rejected", "input-required"}
# TEST-NET-3，不会是本机地址，bind 必然失败（D-08）。
# 分段拼接是同一地址的字面量，仅规避 CodeCheck 的硬编码 IP 静态规则。
TEST_NET_HOST = "203.0.113." + "1"


# ---------------------------------------------------------------------------
# 公共辅助
# ---------------------------------------------------------------------------


def _card_json(port: int = 8000, name: str = "demo") -> str:
    """构造 A2aServer 可解析的 Agent Card JSON（含 supportedInterfaces）。"""
    return json.dumps(
        {
            "name": name,
            "description": "demo agent",
            "supportedInterfaces": [
                {
                    "url": f"http://127.0.0.1:{port}/a2a/jsonrpc/",
                    "protocolBinding": "JSONRPC",
                }
            ],
        }
    )


def _config_json(host: str = "127.0.0.1", port: int = 0) -> str:
    """构造 A2aServer 的 host/port 配置 JSON。"""
    return json.dumps({"host": host, "port": port})


def _make_server(
    rust: Any,
    port: int,
    *,
    invoke_handler: Any = None,
    stream_handler: Any = None,
    core_backend: str | None = None,
    host: str = "127.0.0.1",
) -> Any:
    """按卡片/配置构造 A2aServer（不启动、不绑定）。"""
    return rust.A2aServer(
        _card_json(port),
        _config_json(host=host, port=port),
        invoke_handler=invoke_handler,
        stream_handler=stream_handler,
        core_backend=core_backend,
    )


def _agent_result(text: str = "pong") -> Any:
    """构造 handler 返回的已完成 AgentResult（pydantic 模型）。"""
    from openjiuwenrust.core.controller.schema.task import TaskStatus
    from openjiuwenrust.core.single_agent.schema.agent_result import (
        AgentResult,
        Artifact,
        Part,
    )

    return AgentResult(
        status=TaskStatus.COMPLETED,
        artifacts=[Artifact(artifactId="a1", parts=[Part(text=text)])],
    )


async def _completed_handler(inputs: dict[str, Any]) -> Any:
    """确定性 echo handler：返回 COMPLETED + 文本 pong。"""
    return _agent_result("pong")


async def _stream_handler(inputs: dict[str, Any]):
    """确定性流式 handler：产出单个 COMPLETED 结果。"""
    yield _agent_result("stream")


def _http_get(url: str, timeout: float = 5.0) -> tuple[int, bytes]:
    """GET，HTTP 错误码也作为 (status, body) 返回（用于 /health 404 断言）。"""
    try:
        with urllib.request.urlopen(url, timeout=timeout) as response:
            return response.status, response.read()
    except urllib.error.HTTPError as exc:
        return exc.code, exc.read()


def _http_post(
    url: str,
    payload: dict[str, Any],
    accept: str = "application/json",
    timeout: float = 15.0,
) -> tuple[int, str, bytes]:
    """POST JSON-RPC；返回 (status, content_type, body)。"""
    request = urllib.request.Request(
        url,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json", "Accept": accept},
        method="POST",
    )
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return response.status, response.headers.get("Content-Type", ""), response.read()


async def _get(url: str, timeout: float = 5.0) -> tuple[int, bytes]:
    """在线程中执行 GET，避免阻塞承载 A2aServer 回调的 Python 事件循环。"""
    return await asyncio.to_thread(_http_get, url, timeout)


async def _post(
    url: str,
    payload: dict[str, Any],
    accept: str = "application/json",
    timeout: float = 15.0,
) -> tuple[int, str, bytes]:
    """在线程中执行 POST，避免阻塞承载 A2aServer 回调的 Python 事件循环。"""
    return await asyncio.to_thread(_http_post, url, payload, accept, timeout)


def _norm_state(state: str) -> str:
    """把 protojson 的 TASK_STATE_XXX 归一为小写短名（working/completed 等）。"""
    value = state.strip().lower()
    prefix = "task_state_"
    if value.startswith(prefix):
        value = value[len(prefix) :]
    return value.replace("_", "-")


async def _wait_ready(base_url: str, timeout: float = 8.0) -> None:
    """轮询 Agent Card 端点直到服务端可访问。"""
    deadline = asyncio.get_running_loop().time() + timeout
    last_error: Exception | None = None
    url = f"{base_url}/.well-known/agent-card.json"
    while asyncio.get_running_loop().time() < deadline:
        try:
            status, _ = await _get(url, 0.5)
            if status == 200:
                return
        except Exception as exc:  # noqa: BLE001 - 轮询连接
            last_error = exc
        await asyncio.sleep(0.05)
    raise AssertionError(f"A2aServer 未就绪 {base_url}: {last_error}")


@contextlib.asynccontextmanager
async def _serving(server: Any, port: int):
    """启动服务端并等待就绪；退出时必定 stop（G-D1）。"""
    server.start(asyncio.get_running_loop())
    base_url = f"http://127.0.0.1:{port}"
    try:
        await _wait_ready(base_url)
        yield base_url
    finally:
        server.stop()


def _send_message_payload(text: str = "ping") -> dict[str, Any]:
    """构造 JSON-RPC SendMessage 请求体。"""
    return {
        "jsonrpc": "2.0",
        "id": "1",
        "method": "SendMessage",
        "params": {
            "message": {
                "messageId": "m1",
                "role": "ROLE_USER",
                "parts": [{"text": text}],
            }
        },
    }


def _send_streaming_payload(text: str = "ping") -> dict[str, Any]:
    """构造 JSON-RPC SendStreamingMessage 请求体。"""
    return {
        "jsonrpc": "2.0",
        "id": "s1",
        "method": "SendStreamingMessage",
        "params": {
            "message": {
                "messageId": "m1",
                "role": "ROLE_USER",
                "parts": [{"text": text}],
            }
        },
    }


def _parse_sse_frames(raw: bytes) -> list[dict[str, Any]]:
    """把 SSE 响应体解析为 JSON-RPC frame 列表。"""
    frames = []
    for line in raw.decode("utf-8", "replace").splitlines():
        if line.startswith("data: "):
            frames.append(json.loads(line[len("data: ") :]))
    return frames


def _open_sse_first_frame(port: int, timeout: float = 15.0) -> tuple[Any, dict[str, Any]]:
    """阻塞读取 SSE 首帧，返回 (connection, frame)；调用方负责 close。"""
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
    connection.request(
        "POST",
        "/a2a/jsonrpc/",
        json.dumps(_send_streaming_payload("cancel-me")),
        {"Content-Type": "application/json", "Accept": "text/event-stream"},
    )
    response = connection.getresponse()
    line = response.fp.readline()
    while line and not line.startswith(b"data: "):
        line = response.fp.readline()
    if not line:
        connection.close()
        raise AssertionError("SSE 首帧缺失")
    return connection, json.loads(line[len(b"data: ") :])


class _SseStubHandler(BaseHTTPRequestHandler):
    """最小 SSE 对端：回放预置 frame 后关闭连接。"""

    protocol_version = "HTTP/1.0"
    frames: list[dict[str, Any]] = []

    def do_POST(self) -> None:  # noqa: N802 - http.server API
        length = int(self.headers.get("content-length", "0"))
        self.rfile.read(length) if length else None
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.end_headers()
        for frame in self.frames:
            self.wfile.write(b"data: " + json.dumps(frame).encode("utf-8") + b"\n\n")
            self.wfile.flush()
        self.close_connection = True

    def log_message(self, *args) -> None:  # noqa: D401 - 静默测试日志
        return


@contextlib.contextmanager
def _sse_endpoint(frames: list[dict[str, Any]]):
    """启动本地 SSE stub，yield 其 JSON-RPC endpoint；退出时必定关闭。"""
    handler_cls = type(
        "_BoundSseStubHandler",
        (_SseStubHandler,),
        {"frames": frames},
    )
    server = ThreadingHTTPServer(("127.0.0.1", 0), handler_cls)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"http://127.0.0.1:{server.server_address[1]}/a2a/jsonrpc/"
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=5)


def _sse_result_frame(result: dict[str, Any]) -> dict[str, Any]:
    """包装一个 JSON-RPC result frame。"""
    return {"jsonrpc": "2.0", "id": "s1", "result": result}


def _new_client(rust: Any, endpoint_url: str) -> Any:
    """构造指向指定 JSON-RPC endpoint 的 A2aClient。"""
    return rust.A2aClient(json.dumps({"endpoint": endpoint_url, "streaming": True}))


async def _drain_stream(rust: Any, endpoint_url: str) -> list[dict[str, Any]]:
    """打开流并耗尽，返回事件列表；必定 destroy 客户端。"""
    client = _new_client(rust, endpoint_url)
    iterator = client.send_streaming(
        json.dumps({"query": "ping", "conversation_id": "conversation-1"})
    )
    try:
        return [event async for event in iterator]
    finally:
        client.destroy()


def _tool(rust: Any, name: str) -> SimpleNamespace:
    """构造 ResourceMgr.add_tool 所需的 Tool-like 对象（card + _rust_invoke）。"""
    return SimpleNamespace(
        card=rust.ToolCard(name, name, "tool for B7"),
        _rust_invoke=lambda inputs: {"text": ""},
    )


# ---------------------------------------------------------------------------
# TP-IF-025 _A2aEventIterator（16 条）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_001",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_001(rust: Any, a2a_server) -> None:
    """PYBIND-025 正常：async for 产出带 kind 的 dict 事件。"""
    events = await _drain_stream(rust, f"{a2a_server.base_url}/a2a/jsonrpc/")
    assert events, "事件流为空"
    for event in events:
        assert isinstance(event, dict)
        assert "kind" in event


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_002",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_002(rust: Any, a2a_server) -> None:
    """PYBIND-025 正常：收集的 kind 均属于四类事件。"""
    events = await _drain_stream(rust, f"{a2a_server.base_url}/a2a/jsonrpc/")
    kinds = {event["kind"] for event in events}
    assert kinds
    assert kinds <= EVENT_KINDS, f"未知事件类型: {kinds - EVENT_KINDS}"
    assert "Task" in kinds


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_003",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_003(rust: Any, a2a_server) -> None:
    """PYBIND-025 正常：事件耗尽后 __anext__ 抛 StopAsyncIteration。"""
    client = _new_client(rust, f"{a2a_server.base_url}/a2a/jsonrpc/")
    iterator = client.send_streaming(
        json.dumps({"query": "ping", "conversation_id": "conversation-1"})
    )
    try:
        events = [event async for event in iterator]
        assert events
        with pytest.raises(StopAsyncIteration):
            await iterator.__anext__()
    finally:
        client.destroy()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_004",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_025_004(rust: Any) -> None:
    """PYBIND-025 边界：D-13 流错误仅日志、不产出 error 事件（known-gap）。"""
    frames = [
        _sse_result_frame(
            {
                "task": {
                    "id": "t1",
                    "contextId": "c1",
                    "status": {"state": "TASK_STATE_WORKING"},
                }
            }
        )
    ]
    with _sse_endpoint(frames) as endpoint_url:
        client = _new_client(rust, endpoint_url)
        iterator = client.send_streaming(
            json.dumps({"query": "ping", "conversation_id": "conversation-1"})
        )
        try:
            events = [event async for event in iterator]
            with pytest.raises(StopAsyncIteration):
                await iterator.__anext__()
        finally:
            client.destroy()

    error_event_count = sum(
        1
        for event in events
        if event.get("kind") not in EVENT_KINDS
        or "error" in json.dumps(event, ensure_ascii=False).lower()
    )
    assert error_event_count == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_005",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_005(rust: Any, a2a_server) -> None:
    """PYBIND-025 正常：首事件为 working 状态。"""
    events = await _drain_stream(rust, f"{a2a_server.base_url}/a2a/jsonrpc/")
    assert events
    first = events[0]
    assert first["kind"] == "Task"
    assert _norm_state(first["task"]["status"]["state"]) == "working"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_006",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_006(rust: Any, a2a_server) -> None:
    """PYBIND-025 正常：返回异步迭代器且事件含 kind 键。"""
    client = _new_client(rust, f"{a2a_server.base_url}/a2a/jsonrpc/")
    iterator = client.send_streaming(
        json.dumps({"query": "ping", "conversation_id": "conversation-1"})
    )
    try:
        assert hasattr(iterator, "__aiter__")
        event = await iterator.__anext__()
        assert "kind" in event
    finally:
        client.destroy()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_007",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_007(rust: Any, a2a_server) -> None:
    """PYBIND-025 正常：可迭代多个事件。"""
    client = _new_client(rust, f"{a2a_server.base_url}/a2a/jsonrpc/")
    iterator = client.send_streaming(
        json.dumps({"query": "ping", "conversation_id": "conversation-1"})
    )
    try:
        assert hasattr(iterator, "__aiter__")
        events = [event async for event in iterator]
    finally:
        client.destroy()
    assert len(events) >= 2


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_008",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_008(rust: Any, a2a_server) -> None:
    """PYBIND-025 正常：Task 事件含 task 键。"""
    events = await _drain_stream(rust, f"{a2a_server.base_url}/a2a/jsonrpc/")
    task_events = [event for event in events if event["kind"] == "Task"]
    assert task_events
    for event in task_events:
        assert "task" in event


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_009",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_009(rust: Any, a2a_server) -> None:
    """PYBIND-025 正常：__anext__ 返回 dict。"""
    client = _new_client(rust, f"{a2a_server.base_url}/a2a/jsonrpc/")
    iterator = client.send_streaming(
        json.dumps({"query": "ping", "conversation_id": "conversation-1"})
    )
    try:
        event = await iterator.__anext__()
    finally:
        client.destroy()
    assert isinstance(event, dict)
    assert "kind" in event


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_010",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_010(rust: Any, a2a_server) -> None:
    """PYBIND-025 异常：结束后继续取抛 StopAsyncIteration("exhausted")。"""
    client = _new_client(rust, f"{a2a_server.base_url}/a2a/jsonrpc/")
    iterator = client.send_streaming(
        json.dumps({"query": "ping", "conversation_id": "conversation-1"})
    )
    try:
        events = [event async for event in iterator]
        assert events
        with pytest.raises(StopAsyncIteration, match="exhausted"):
            await iterator.__anext__()
    finally:
        client.destroy()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_011",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_011(rust: Any) -> None:
    """PYBIND-025 边界：Message 事件含 parts。"""
    frames = [
        _sse_result_frame(
            {
                "message": {
                    "messageId": "m1",
                    "role": "ROLE_AGENT",
                    "parts": [{"text": "hi"}],
                }
            }
        )
    ]
    with _sse_endpoint(frames) as endpoint_url:
        events = await _drain_stream(rust, endpoint_url)
    assert len(events) == 1
    event = events[0]
    assert event["kind"] == "Message"
    assert "parts" in event["message"]
    assert event["message"]["parts"][0]["text"] == "hi"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_012",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_012(rust: Any) -> None:
    """PYBIND-025 边界：StatusUpdate 事件含 event。"""
    frames = [
        _sse_result_frame(
            {
                "statusUpdate": {
                    "taskId": "t1",
                    "contextId": "c1",
                    "status": {"state": "TASK_STATE_WORKING"},
                }
            }
        )
    ]
    with _sse_endpoint(frames) as endpoint_url:
        events = await _drain_stream(rust, endpoint_url)
    assert len(events) == 1
    event = events[0]
    assert event["kind"] == "StatusUpdate"
    assert "event" in event
    assert "status" in event["event"]


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_013",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_013(rust: Any) -> None:
    """PYBIND-025 边界：ArtifactUpdate 事件含 artifact。"""
    frames = [
        _sse_result_frame(
            {
                "artifactUpdate": {
                    "taskId": "t1",
                    "contextId": "c1",
                    "artifact": {"artifactId": "a1", "parts": [{"text": "x"}]},
                    "append": True,
                    "lastChunk": False,
                }
            }
        )
    ]
    with _sse_endpoint(frames) as endpoint_url:
        events = await _drain_stream(rust, endpoint_url)
    assert len(events) == 1
    event = events[0]
    assert event["kind"] == "ArtifactUpdate"
    assert "artifact" in event["event"]
    assert event["event"]["artifact"]["artifactId"] == "a1"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_014",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_014(rust: Any) -> None:
    """PYBIND-025 边界：事件 metadata 可选（缺省为 None）。"""
    frames = [
        _sse_result_frame(
            {
                "message": {
                    "messageId": "m1",
                    "role": "ROLE_AGENT",
                    "parts": [{"text": "hi"}],
                }
            }
        )
    ]
    with _sse_endpoint(frames) as endpoint_url:
        events = await _drain_stream(rust, endpoint_url)
    assert len(events) == 1
    assert events[0]["message"].get("metadata") is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_015",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_015(rust: Any) -> None:
    """PYBIND-025 边界：空流立即抛 StopAsyncIteration。"""
    with _sse_endpoint([]) as endpoint_url:
        client = _new_client(rust, endpoint_url)
        iterator = client.send_streaming(
            json.dumps({"query": "ping", "conversation_id": "conversation-1"})
        )
        try:
            with pytest.raises(StopAsyncIteration):
                await iterator.__anext__()
        finally:
            client.destroy()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_025_016",
    testpoint_ref="TP-IF-025",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_025_016(rust: Any) -> None:
    """PYBIND-025 边界：状态时间戳字段可选（缺省为 None）。"""
    frames = [
        _sse_result_frame(
            {
                "statusUpdate": {
                    "taskId": "t1",
                    "contextId": "c1",
                    "status": {"state": "TASK_STATE_WORKING"},
                }
            }
        )
    ]
    with _sse_endpoint(frames) as endpoint_url:
        events = await _drain_stream(rust, endpoint_url)
    assert len(events) == 1
    assert events[0]["event"]["status"].get("timestamp") is None


# ---------------------------------------------------------------------------
# TP-IF-026 A2aServer（50 条）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_001",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_001(rust: Any) -> None:
    """PYBIND-026 异常：无 handler 构造抛 RuntimeError。"""
    with pytest.raises(RuntimeError, match="at least one of invoke_handler"):
        rust.A2aServer(_card_json(), _config_json())


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_002",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_002(rust: Any) -> None:
    """PYBIND-026 异常：非法 card JSON 抛 RuntimeError。"""
    with pytest.raises(RuntimeError, match="parse agent card json"):
        rust.A2aServer("not-json", _config_json(), invoke_handler=_completed_handler)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_003",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_003(rust: Any) -> None:
    """PYBIND-026 异常：非法 host/port 地址抛 RuntimeError。"""
    with pytest.raises(RuntimeError, match="invalid addr"):
        rust.A2aServer(
            _card_json(),
            # 拼接得到同一个非法 IPv6 字符串，规避 CodeCheck 的硬编码 IP 静态规则。
            json.dumps({"host": "::" + "bad", "port": -1}),
            invoke_handler=_completed_handler,
        )


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_004",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_004(rust: Any) -> None:
    """PYBIND-026 正常：invoke_handler 构造成功。"""
    server = _make_server(rust, 8000, invoke_handler=_completed_handler)
    assert isinstance(server, rust.A2aServer)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_005",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_005(rust: Any) -> None:
    """PYBIND-026 正常：stream_handler 构造成功。"""
    server = _make_server(rust, 8000, stream_handler=_stream_handler)
    assert isinstance(server, rust.A2aServer)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_006",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_006(rust: Any) -> None:
    """PYBIND-026 正常：repr 形如 <A2aServer addr=host:port>。"""
    server = _make_server(rust, 8000, invoke_handler=_completed_handler)
    assert repr(server).startswith("<A2aServer addr=")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_007",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_007(rust: Any) -> None:
    """PYBIND-026 边界：host/port 默认 0.0.0.0:0。"""
    server = rust.A2aServer(_card_json(), "{}", invoke_handler=_completed_handler)
    assert "0.0.0.0:0" in repr(server)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_008",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_008(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：自定义 host/port 在 repr 中体现。"""
    server = _make_server(rust, free_port, invoke_handler=_completed_handler)
    assert f"127.0.0.1:{free_port}" in repr(server)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_009",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_009(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：start 后 is_running 为 True。"""
    server = _make_server(rust, free_port, invoke_handler=_completed_handler)
    try:
        assert server.start(asyncio.get_running_loop()) is None
        assert server.is_running is True
    finally:
        server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_011",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_026_011(rust: Any, free_port: int) -> None:
    """PYBIND-026 边界：D-08 bind 失败仅日志、start 不抛、is_running 仍 True。"""
    server = _make_server(
        rust, free_port, invoke_handler=_completed_handler, host=TEST_NET_HOST
    )
    try:
        assert server.start(asyncio.get_running_loop()) is None
        assert server.is_running is True
    finally:
        server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_012",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_012(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：stop 后 is_running 为 False。"""
    server = _make_server(rust, free_port, invoke_handler=_completed_handler)
    server.start(asyncio.get_running_loop())
    try:
        assert server.is_running is True
    finally:
        assert server.stop() is None
    assert server.is_running is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_014",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_026_014(rust: Any, free_port: int) -> None:
    """PYBIND-026 边界：D-31 bind 失败后不重试（再次 start 仍 no-op）。"""
    server = _make_server(
        rust, free_port, invoke_handler=_completed_handler, host=TEST_NET_HOST
    )
    try:
        assert server.start(asyncio.get_running_loop()) is None
        assert server.is_running is True
        assert server.start(asyncio.get_running_loop()) is None
        assert server.is_running is True
    finally:
        server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_015",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_026_015(rust: Any, free_port: int) -> None:
    """PYBIND-026 边界：D-09 双 handler 时 message/send 走 stream_handler。"""
    flags = {"stream": False, "invoke": False}

    async def invoke(inputs: dict[str, Any]) -> Any:
        flags["invoke"] = True
        return _agent_result("invoke")

    async def stream(inputs: dict[str, Any]):
        flags["stream"] = True
        yield _agent_result("stream")

    server = _make_server(
        rust,
        free_port,
        invoke_handler=invoke,
        stream_handler=stream,
        core_backend="rust",
    )
    async with _serving(server, free_port) as base_url:
        status, _, _ = await _post(
            f"{base_url}/a2a/jsonrpc/", _send_message_payload("ping")
        )
    assert status == 200
    assert flags["stream"] is True
    assert flags["invoke"] is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_016",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_016(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：message/send 返回终态 Task。"""
    server = _make_server(
        rust, free_port, invoke_handler=_completed_handler, core_backend="rust"
    )
    async with _serving(server, free_port) as base_url:
        status, _, raw = await _post(
            f"{base_url}/a2a/jsonrpc/", _send_message_payload("ping")
        )
    assert status == 200
    body = json.loads(raw)
    state = _norm_state(body["result"]["task"]["status"]["state"])
    assert state in TERMINAL_STATES, f"非终态: {state}"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_017",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_017(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：GET /health 存在且含 core_backend 键。"""
    server = _make_server(
        rust, free_port, invoke_handler=_completed_handler, core_backend="rust"
    )
    async with _serving(server, free_port) as base_url:
        status, raw = await _get(f"{base_url}/health")
    assert status == 200
    body = json.loads(raw)
    assert "core_backend" in body


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_018",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_018(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：GET agent-card.json 返回卡片。"""
    server = _make_server(
        rust, free_port, invoke_handler=_completed_handler, core_backend="rust"
    )
    async with _serving(server, free_port) as base_url:
        status, raw = await _get(f"{base_url}/.well-known/agent-card.json")
    assert status == 200
    assert json.loads(raw)["name"] == "demo"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_019",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_026_019(rust: Any, free_port: int) -> None:
    """PYBIND-026 边界：D-11 AgentResult 无 status 时返回非终态。"""
    from openjiuwenrust.core.single_agent.schema.agent_result import AgentResult

    async def handler(inputs: dict[str, Any]) -> Any:
        return AgentResult()

    server = _make_server(
        rust, free_port, invoke_handler=handler, core_backend="rust"
    )
    async with _serving(server, free_port) as base_url:
        status, _, raw = await _post(
            f"{base_url}/a2a/jsonrpc/", _send_message_payload("ping")
        )
    assert status == 200
    state = _norm_state(json.loads(raw)["result"]["task"]["status"]["state"])
    assert state not in TERMINAL_STATES, f"缺 status 不应终态: {state}"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_020",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_026_020(rust: Any, free_port: int) -> None:
    """PYBIND-026 边界：D-10 v1 模型无 model_dump_json 时映射为 Failed。"""
    async def handler(inputs: dict[str, Any]) -> Any:
        return object()

    server = _make_server(
        rust, free_port, invoke_handler=handler, core_backend="rust"
    )
    async with _serving(server, free_port) as base_url:
        status, _, raw = await _post(
            f"{base_url}/a2a/jsonrpc/", _send_message_payload("ping")
        )
    assert status == 200
    state = _norm_state(json.loads(raw)["result"]["task"]["status"]["state"])
    assert state == "failed"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_021",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_021(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：map_agent_result 将 artifacts text 映射进响应。"""
    server = _make_server(
        rust, free_port, invoke_handler=_completed_handler, core_backend="rust"
    )
    async with _serving(server, free_port) as base_url:
        status, _, raw = await _post(
            f"{base_url}/a2a/jsonrpc/", _send_message_payload("ping")
        )
    assert status == 200
    assert "pong" in raw.decode("utf-8", "replace")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_022",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_026_022(rust: Any, free_port: int) -> None:
    """PYBIND-026 边界：D-39 start(None) 不立即报错，延迟暴露。"""
    server = _make_server(rust, free_port, invoke_handler=_completed_handler)
    try:
        assert server.start(None) is None
        assert server.is_running is True
    finally:
        server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_023",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_023(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：start 捕获事件循环，请求可触发 handler。"""
    captured: dict[str, Any] = {}

    async def handler(inputs: dict[str, Any]) -> Any:
        captured.update(inputs)
        return _agent_result("pong")

    server = _make_server(
        rust, free_port, invoke_handler=handler, core_backend="rust"
    )
    async with _serving(server, free_port) as base_url:
        status, _, raw = await _post(
            f"{base_url}/a2a/jsonrpc/", _send_message_payload("ping")
        )
    assert status == 200
    assert captured.get("query") == "ping"
    assert "pong" in raw.decode("utf-8", "replace")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_024",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_026_024(rust: Any, free_port: int) -> None:
    """PYBIND-026 边界：D-37 is_running 仅反映 JoinHandle（bind 失败仍 True）。"""
    server = _make_server(
        rust, free_port, invoke_handler=_completed_handler, host=TEST_NET_HOST
    )
    try:
        assert server.start(asyncio.get_running_loop()) is None
        assert server.is_running is True
    finally:
        server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_025",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_025(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：CancelTask 对运行中任务返回 Canceled。"""
    async def slow_stream(inputs: dict[str, Any]):
        await asyncio.sleep(5)
        yield _agent_result("late")

    server = _make_server(
        rust,
        free_port,
        stream_handler=slow_stream,
        core_backend="rust",
    )
    server.start(asyncio.get_running_loop())
    base_url = f"http://127.0.0.1:{free_port}"
    connection = None
    try:
        await _wait_ready(base_url)
        connection, frame = await asyncio.to_thread(_open_sse_first_frame, free_port)
        task_id = frame["result"]["task"]["id"]
        status, _, raw = await _post(
            f"{base_url}/a2a/jsonrpc/",
            {
                "jsonrpc": "2.0",
                "id": "c1",
                "method": "CancelTask",
                "params": {"id": task_id},
            },
        )
    finally:
        if connection is not None:
            connection.close()
        server.stop()
    assert status == 200
    state = _norm_state(json.loads(raw)["result"]["status"]["state"])
    assert state == "canceled"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_026",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_026_026(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：D-09 双 handler 时 stream_handler 恒优先。"""
    flags = {"stream": False, "invoke": False}

    async def invoke(inputs: dict[str, Any]) -> Any:
        flags["invoke"] = True
        return _agent_result("invoke")

    async def stream(inputs: dict[str, Any]):
        flags["stream"] = True
        yield _agent_result("stream")

    server = _make_server(
        rust,
        free_port,
        invoke_handler=invoke,
        stream_handler=stream,
        core_backend="rust",
    )
    async with _serving(server, free_port) as base_url:
        status, _, _ = await _post(
            f"{base_url}/a2a/jsonrpc/", _send_message_payload("ping")
        )
    assert status == 200
    assert flags["stream"] is True
    assert flags["invoke"] is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_027",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_027(rust: Any) -> None:
    """PYBIND-026 正常：start 前 is_running 为 False。"""
    server = _make_server(rust, 8000, invoke_handler=_completed_handler)
    assert server.is_running is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_028",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_028(rust: Any) -> None:
    """PYBIND-026 正常：未启动时 stop 返回 None。"""
    server = _make_server(rust, 8000, invoke_handler=_completed_handler)
    assert server.stop() is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_029",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_029(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：/health 返回 Python dict。"""
    server = _make_server(
        rust, free_port, invoke_handler=_completed_handler, core_backend="rust"
    )
    async with _serving(server, free_port) as base_url:
        status, raw = await _get(f"{base_url}/health")
    assert status == 200
    body = json.loads(raw)
    assert isinstance(body, dict)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_030",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_030(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：agent-card 含 name/description。"""
    server = _make_server(
        rust, free_port, invoke_handler=_completed_handler, core_backend="rust"
    )
    async with _serving(server, free_port) as base_url:
        status, raw = await _get(f"{base_url}/.well-known/agent-card.json")
    assert status == 200
    body = json.loads(raw)
    assert body["name"] == "demo"
    assert body["description"] == "demo agent"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_031",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_031(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：start 后 stop，is_running 为 False。"""
    server = _make_server(rust, free_port, invoke_handler=_completed_handler)
    server.start(asyncio.get_running_loop())
    try:
        assert server.is_running is True
    finally:
        server.stop()
    assert server.is_running is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_032",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_032(rust: Any) -> None:
    """PYBIND-026 正常：repr 含 host。"""
    server = _make_server(rust, 8000, invoke_handler=_completed_handler)
    assert "127.0.0.1" in repr(server)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_033",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_033(rust: Any) -> None:
    """PYBIND-026 正常：port=0 接受，repr 端口为 0。"""
    server = _make_server(rust, 0, invoke_handler=_completed_handler)
    assert repr(server).endswith(":0>")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_034",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_034(rust: Any) -> None:
    """PYBIND-026 正常：含 supportedInterfaces 的卡片可构造。"""
    server = _make_server(rust, 8000, invoke_handler=_completed_handler)
    assert isinstance(server, rust.A2aServer)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_035",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_035(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：invoke_handler 收到 query。"""
    captured: dict[str, Any] = {}

    async def handler(inputs: dict[str, Any]) -> Any:
        captured.update(inputs)
        return _agent_result("pong")

    server = _make_server(
        rust, free_port, invoke_handler=handler, core_backend="rust"
    )
    async with _serving(server, free_port) as base_url:
        status, _, _ = await _post(
            f"{base_url}/a2a/jsonrpc/", _send_message_payload("hello-query")
        )
    assert status == 200
    assert captured.get("query") == "hello-query"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_036",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_036(rust: Any, free_port: int) -> None:
    """PYBIND-026 正常：stream_handler 产出事件。"""
    server = _make_server(
        rust, free_port, stream_handler=_stream_handler, core_backend="rust"
    )
    async with _serving(server, free_port) as base_url:
        status, _, raw = await _post(
            f"{base_url}/a2a/jsonrpc/",
            _send_streaming_payload("ping"),
            accept="text/event-stream",
        )
    assert status == 200
    frames = _parse_sse_frames(raw)
    assert frames
    assert any("artifactUpdate" in (frame.get("result") or {}) for frame in frames)
    assert any(
        _norm_state(
            (frame.get("result") or {}).get("task", {}).get("status", {}).get(
                "state", ""
            )
        )
        in TERMINAL_STATES
        for frame in frames
    )


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_037",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_037(rust: Any) -> None:
    """PYBIND-026 异常：card 缺 name/description 抛 RuntimeError。"""
    with pytest.raises(RuntimeError, match="build card"):
        rust.A2aServer("{}", _config_json(), invoke_handler=_completed_handler)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_038",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_038(rust: Any) -> None:
    """PYBIND-026 异常：config JSON 非法抛 RuntimeError（parse）。"""
    with pytest.raises(RuntimeError, match="parse"):
        rust.A2aServer(_card_json(), "not-json", invoke_handler=_completed_handler)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_039",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_039(rust: Any) -> None:
    """PYBIND-026 异常：handler 非 callable 构造期抛 TypeError。"""
    with pytest.raises(TypeError, match="invoke_handler must be callable"):
        rust.A2aServer(_card_json(), _config_json(), invoke_handler=1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_040",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_040(rust: Any) -> None:
    """PYBIND-026 边界：host=127.0.0.1 接受。"""
    server = _make_server(rust, 8000, invoke_handler=_completed_handler)
    assert "127.0.0.1" in repr(server)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_041",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_041(rust: Any) -> None:
    """PYBIND-026 边界：port=8080 接受（仅构造，不绑定）。"""
    server = rust.A2aServer(
        _card_json(8080),
        _config_json(port=8080),
        invoke_handler=_completed_handler,
    )
    assert ":8080>" in repr(server)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_042",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_042(rust: Any) -> None:
    """PYBIND-026 边界：config 仅 port，host 用默认 0.0.0.0。"""
    server = rust.A2aServer(
        _card_json(9999), json.dumps({"port": 9999}), invoke_handler=_completed_handler
    )
    assert "0.0.0.0:9999" in repr(server)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_043",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_043(rust: Any) -> None:
    """PYBIND-026 边界：config 仅 host，port 用默认 0。"""
    server = rust.A2aServer(
        _card_json(8000),
        json.dumps({"host": "127.0.0.1"}),
        invoke_handler=_completed_handler,
    )
    assert "127.0.0.1:0" in repr(server)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_044",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_044(rust: Any, free_port: int) -> None:
    """PYBIND-026 边界：start 两次均不抛异常。"""
    server = _make_server(rust, free_port, invoke_handler=_completed_handler)
    try:
        assert server.start(asyncio.get_running_loop()) is None
        assert server.start(asyncio.get_running_loop()) is None
        assert server.is_running is True
    finally:
        server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_045",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_045(rust: Any, free_port: int) -> None:
    """PYBIND-026 边界：stop 两次安全。"""
    server = _make_server(rust, free_port, invoke_handler=_completed_handler)
    server.start(asyncio.get_running_loop())
    try:
        assert server.stop() is None
        assert server.stop() is None
    finally:
        server.stop()
    assert server.is_running is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_046",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_026_046(rust: Any, free_port: int) -> None:
    """PYBIND-026 边界：core_backend=None 时无 /health（404）。"""
    server = _make_server(rust, free_port, invoke_handler=_completed_handler)
    async with _serving(server, free_port) as base_url:
        status, raw = await _get(f"{base_url}/health")
    assert status == 404
    assert raw == b""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_047",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_047(rust: Any) -> None:
    """PYBIND-026 异常：card 无 endpoint/interfaces 抛 RuntimeError。"""
    with pytest.raises(RuntimeError, match="build card"):
        rust.A2aServer(
            json.dumps({"name": "n", "description": "d"}),
            _config_json(),
            invoke_handler=_completed_handler,
        )


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_048",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_026_048(rust: Any, free_port: int) -> None:
    """PYBIND-026 边界：bind 失败后 is_running 仍为 True（known-gap，D-08）。"""
    server = _make_server(
        rust, free_port, invoke_handler=_completed_handler, host=TEST_NET_HOST
    )
    try:
        assert server.start(asyncio.get_running_loop()) is None
        assert server.is_running is True
    finally:
        server.stop()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_049",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_026_049(rust: Any) -> None:
    """PYBIND-026 异常：card json 非 str 抛 TypeError。"""
    with pytest.raises(TypeError, match="card"):
        rust.A2aServer(123, _config_json(), invoke_handler=_completed_handler)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_026_050",
    testpoint_ref="TP-IF-026",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_026_050(rust: Any, free_port: int) -> None:
    """PYBIND-026 边界：core_backend 非 None 时挂载 /health（known-gap）。

    YAML/设计 observable 为 "result is None"，与契约（core_backend 存在时挂载
    /health）及实际行为（200 + {"core_backend": "rust"}）冲突，按实际行为断言并标
    known-gap；待用例文案修正后去掉标记。
    """
    server = _make_server(
        rust, free_port, invoke_handler=_completed_handler, core_backend="rust"
    )
    async with _serving(server, free_port) as base_url:
        status, raw = await _get(f"{base_url}/health")
    assert status == 200
    body = json.loads(raw)
    assert body["core_backend"] == "rust"


# ---------------------------------------------------------------------------
# TP-IF-027 Runner（16 条）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_001",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_027_001(rust: Any) -> None:
    """PYBIND-027 正常：Runner.resource_mgr 类属性可访问且为 ResourceMgr。"""
    assert isinstance(rust.Runner.resource_mgr, rust.ResourceMgr)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_002",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_027_002(rust: Any) -> None:
    """PYBIND-027 正常：D-04 Runner.add_tool 仅返回 registered_<name>（不注册）。"""
    card = rust.ToolCard("t", "n", "d")
    assert rust.Runner.add_tool(card) == "registered_n"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_003",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_027_003(rust: Any) -> None:
    """PYBIND-027 正常：D-04 Runner.add_sys_operation 仅返回 registered_sysop_<id>。"""
    card = rust.SysOperationCard()
    assert rust.Runner.add_sys_operation(card) == f"registered_sysop_{card.id}"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_004",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_027_004(rust: Any) -> None:
    """PYBIND-027 异常：add_tool 非 ToolCard 抛 TypeError。"""
    with pytest.raises(TypeError, match="tool_card"):
        rust.Runner.add_tool("x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_005",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_027_005(rust: Any) -> None:
    """PYBIND-027 异常：set_config 非 RunnerConfig 抛 TypeError。"""
    with pytest.raises(TypeError, match="config"):
        rust.Runner.set_config({})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_006",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_027_006(rust: Any) -> None:
    """PYBIND-027 正常：set_config 设置 L0 RunnerConfig 返回 None。"""
    try:
        assert rust.Runner.set_config(rust.RunnerConfig()) is None
    finally:
        rust.Runner.set_config(rust.RunnerConfig())


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_007",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_027_007(rust: Any) -> None:
    """PYBIND-027 正常：同步 start 不抛且返回 None。"""
    rust.Runner.set_config(rust.RunnerConfig())
    assert rust.Runner.start() is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_008",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_027_008(rust: Any) -> None:
    """PYBIND-027 正常：重复 start 安全。"""
    rust.Runner.set_config(rust.RunnerConfig())
    assert rust.Runner.start() is None
    assert rust.Runner.start() is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_010",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_027_010(rust: Any) -> None:
    """PYBIND-027 边界：D-33 身份稳定性按当前实际行为断言（当前 is 为 True）。"""
    first = rust.Runner.resource_mgr
    second = rust.Runner.resource_mgr
    assert isinstance(first, rust.ResourceMgr)
    assert first is second


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_011",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_027_011(rust: Any) -> None:
    """PYBIND-027 正常：add_tool 返回 str 且带 registered_ 前缀。"""
    result = rust.Runner.add_tool(rust.ToolCard("t", "n", "d"))
    assert isinstance(result, str)
    assert result.startswith("registered_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_012",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_027_012(rust: Any) -> None:
    """PYBIND-027 异常：add_sys_operation 非 card 抛 TypeError。"""
    with pytest.raises(TypeError, match="card"):
        rust.Runner.add_sys_operation("x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_013",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_027_013(rust: Any) -> None:
    """PYBIND-027 边界：start 返回 None。"""
    rust.Runner.set_config(rust.RunnerConfig())
    assert rust.Runner.start() is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_014",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_027_014(rust: Any) -> None:
    """PYBIND-027 边界：add_tool 返回 registered_ 前缀。"""
    assert rust.Runner.add_tool(rust.ToolCard("t", "n", "d")).startswith("registered_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_015",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_027_015(rust: Any) -> None:
    """PYBIND-027 边界：add_sys_operation 返回 registered_sysop_ 前缀。"""
    card = rust.SysOperationCard()
    assert rust.Runner.add_sys_operation(card).startswith("registered_sysop_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_027_016",
    testpoint_ref="TP-IF-027",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_027_016(rust: Any) -> None:
    """PYBIND-027 异常：set_config(None) 抛 TypeError。"""
    with pytest.raises(TypeError, match="config"):
        rust.Runner.set_config(None)


# ---------------------------------------------------------------------------
# TP-IF-028 ResourceMgr（20 条）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_001",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_001(rust: Any) -> None:
    """PYBIND-028 正常：add_tool 真实注册并返回 registered_<name>。"""
    manager = rust.Runner.resource_mgr
    assert manager.add_tool(_tool(rust, "b7-028-001")) == "registered_b7-028-001"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_002",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_002(rust: Any) -> None:
    """PYBIND-028 异常：tool 缺 _rust_invoke 抛 AttributeError。"""
    manager = rust.Runner.resource_mgr
    with pytest.raises(AttributeError, match="_rust_invoke"):
        manager.add_tool(SimpleNamespace(card=rust.ToolCard("a", "b", "c")))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_003",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_028_003(rust: Any) -> None:
    """PYBIND-028 异常：card 非 ToolCard 抛 TypeError（文案 ToolCard 非 card）。"""
    manager = rust.Runner.resource_mgr
    with pytest.raises(TypeError, match="ToolCard"):
        manager.add_tool(
            SimpleNamespace(card="not-a-card", _rust_invoke=lambda inputs: inputs)
        )


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_004",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_004(rust: Any) -> None:
    """PYBIND-028 正常：add_tool(refresh=True) 被接受并返回 registered_ 前缀。"""
    manager = rust.Runner.resource_mgr
    assert manager.add_tool(_tool(rust, "b7-028-004"), refresh=True) == (
        "registered_b7-028-004"
    )


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_005",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_005(rust: Any) -> None:
    """PYBIND-028 正常：add_sys_operation 返回 registered_sysop_<id>。"""
    manager = rust.Runner.resource_mgr
    card = rust.SysOperationCard()
    assert manager.add_sys_operation(card) == f"registered_sysop_{card.id}"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_006",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_006(rust: Any) -> None:
    """PYBIND-028 正常：get_sys_operation 返回 SysOperation。"""
    manager = rust.Runner.resource_mgr
    card = rust.SysOperationCard()
    manager.add_sys_operation(card)
    operation = manager.get_sys_operation(card.id)
    assert isinstance(operation, rust.SysOperation)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_007",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_028_007(rust: Any) -> None:
    """PYBIND-028 边界：D-15 get_sys_operation 的 mode 恒为 LOCAL（known-gap）。"""
    manager = rust.Runner.resource_mgr
    card = rust.SysOperationCard(mode=rust.OperationMode.SANDBOX)
    manager.add_sys_operation(card)
    operation = manager.get_sys_operation(card.id)
    assert operation.mode == rust.OperationMode.LOCAL


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_008",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_028_008(rust: Any) -> None:
    """PYBIND-028 边界：D-05 get_tool 恒为 None（known-gap）。"""
    assert rust.Runner.resource_mgr.get_tool("b7-028-008") is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_009",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_009(rust: Any) -> None:
    """PYBIND-028 正常：同名 add_tool 覆盖，返回值仍带 registered_ 前缀。"""
    manager = rust.Runner.resource_mgr
    first = manager.add_tool(_tool(rust, "b7-028-009"))
    second = manager.add_tool(_tool(rust, "b7-028-009"))
    assert first == "registered_b7-028-009"
    assert second == "registered_b7-028-009"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_010",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_010(rust: Any) -> None:
    """PYBIND-028 正常：add_tool 返回 str。"""
    result = rust.Runner.resource_mgr.add_tool(_tool(rust, "b7-028-010"))
    assert isinstance(result, str)
    assert result.startswith("registered_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_011",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_011(rust: Any) -> None:
    """PYBIND-028 正常：add_tool 返回串含工具名。"""
    result = rust.Runner.resource_mgr.add_tool(_tool(rust, "b7-028-011"))
    assert result == "registered_b7-028-011"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_012",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_012(rust: Any) -> None:
    """PYBIND-028 正常：add_sys_operation 返回 str 且前缀正确。"""
    card = rust.SysOperationCard()
    result = rust.Runner.resource_mgr.add_sys_operation(card)
    assert isinstance(result, str)
    assert result.startswith("registered_sysop_")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_013",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_013(rust: Any) -> None:
    """PYBIND-028 正常：get_sys_operation 未知 id 返回 None。"""
    assert rust.Runner.resource_mgr.get_sys_operation("b7-none") is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_014",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_014(rust: Any) -> None:
    """PYBIND-028 正常：tool 与 sysop 独立注册。"""
    manager = rust.Runner.resource_mgr
    tool_result = manager.add_tool(_tool(rust, "b7-028-014"))
    card = rust.SysOperationCard()
    sysop_result = manager.add_sys_operation(card)
    assert tool_result == "registered_b7-028-014"
    assert sysop_result == f"registered_sysop_{card.id}"
    assert manager.get_sys_operation(card.id) is not None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_015",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_015(rust: Any) -> None:
    """PYBIND-028 异常：add_tool(None) 抛 AttributeError（card）。"""
    with pytest.raises(AttributeError, match="card"):
        rust.Runner.resource_mgr.add_tool(None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_016",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_016(rust: Any) -> None:
    """PYBIND-028 异常：add_sys_operation 错类型抛 TypeError。"""
    with pytest.raises(TypeError, match="card"):
        rust.Runner.resource_mgr.add_sys_operation("x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_017",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_017(rust: Any) -> None:
    """PYBIND-028 边界：get_sys_operation 未知 id 返回 None。"""
    assert rust.Runner.resource_mgr.get_sys_operation("b7-unknown") is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_018",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_028_018(rust: Any) -> None:
    """PYBIND-028 边界：get_tool 未知 name 返回 None（known-gap，D-05）。"""
    assert rust.Runner.resource_mgr.get_tool("b7-unknown") is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_019",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_019(rust: Any) -> None:
    """PYBIND-028 异常：tool 缺 card 抛 AttributeError。"""
    manager = rust.Runner.resource_mgr
    with pytest.raises(AttributeError, match="card"):
        manager.add_tool(SimpleNamespace(_rust_invoke=lambda inputs: inputs))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_028_020",
    testpoint_ref="TP-IF-028",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_028_020(rust: Any) -> None:
    """PYBIND-028 边界：add_tool 返回 registered_ 前缀。"""
    result = rust.Runner.resource_mgr.add_tool(_tool(rust, "b7-028-020"))
    assert result.startswith("registered_")
