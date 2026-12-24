"""Python/PyO3 面测试公共夹具。

夹具：
- rust：导入 `openjiuwenrust._rust`，失败直接 skip（说明“未构建”）。
- tmp_workdir：tmp_path 包装，用于 SysOperation。
- free_port：获取一个本机空闲端口。
- a2a_server：启动 Rust A2aServer（确定性 handler），yield base_url，finally 停止。
- fake_model_server：标准库 http.server 的 OpenAI 兼容 stub（支持流式）。
"""

from __future__ import annotations

import asyncio
import importlib
import json
import socket
import sys
import threading
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from types import SimpleNamespace

import pytest
import pytest_asyncio

sys.path.insert(0, str(Path(__file__).parent))

from harness import assert_raises_code  # noqa: E402,F401  (re-export for tests)


@pytest.fixture(scope="session")
def rust():
    try:
        return importlib.import_module("openjiuwenrust._rust")
    except Exception as exc:  # noqa: BLE001 - 未构建时跳过而不是失败
        pytest.skip(f"openjiuwenrust._rust 未构建或不可导入: {exc}")


@pytest.fixture()
def tmp_workdir(tmp_path):
    return tmp_path


@pytest.fixture()
def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def _http_get(url: str, timeout: float = 1.0) -> bytes:
    with urllib.request.urlopen(url, timeout=timeout) as response:
        return response.read()


async def _wait_http_ready(url: str, timeout: float = 8.0) -> None:
    deadline = asyncio.get_running_loop().time() + timeout
    last_error: Exception | None = None
    while asyncio.get_running_loop().time() < deadline:
        try:
            await asyncio.to_thread(_http_get, url, 0.5)
            return
        except Exception as exc:  # noqa: BLE001 - 轮询连接
            last_error = exc
            await asyncio.sleep(0.1)
    raise AssertionError(f"A2A server not ready at {url}: {last_error}")


@pytest_asyncio.fixture()
async def a2a_server(free_port: int):
    from openjiuwenrust._rust import A2aServer
    from openjiuwenrust.core.controller.schema.task import TaskStatus
    from openjiuwenrust.core.single_agent.schema.agent_result import (
        AgentResult,
        Artifact,
        Part,
    )

    card = json.dumps(
        {
            "name": "demo",
            "description": "demo agent",
            "supportedInterfaces": [
                {
                    "url": f"http://127.0.0.1:{free_port}/a2a/jsonrpc/",
                    "protocolBinding": "JSONRPC",
                }
            ],
        }
    )

    async def invoke_handler(inputs):
        return AgentResult(
            status=TaskStatus.COMPLETED,
            artifacts=[Artifact(artifactId="a1", parts=[Part(text="pong")])],
        )

    server = A2aServer(
        card,
        json.dumps({"host": "127.0.0.1", "port": free_port}),
        invoke_handler=invoke_handler,
        core_backend="rust",
    )
    server.start(asyncio.get_running_loop())
    base_url = f"http://127.0.0.1:{free_port}"
    try:
        await _wait_http_ready(f"{base_url}/health")
        yield SimpleNamespace(base_url=base_url, server=server)
    finally:
        server.stop()


class _FakeModelHandler(BaseHTTPRequestHandler):
    def do_POST(self):  # noqa: N802 - http.server API
        length = int(self.headers.get("content-length", "0"))
        raw = self.rfile.read(length) if length else b"{}"
        try:
            body = json.loads(raw or b"{}")
        except json.JSONDecodeError:
            body = {}

        if body.get("stream"):
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Cache-Control", "no-cache")
            self.end_headers()
            frames = [
                {"choices": [{"index": 0, "delta": {"role": "assistant", "content": "hello "}}]},
                {"choices": [{"index": 0, "delta": {"content": "from stub"}}]},
                {
                    "choices": [
                        {"index": 0, "delta": {}, "finish_reason": "stop"}
                    ]
                },
                {
                    "choices": [],
                    "usage": {"prompt_tokens": 1, "completion_tokens": 2, "total_tokens": 3},
                },
            ]
            for frame in frames:
                self.wfile.write(f"data: {json.dumps(frame)}\n\n".encode("utf-8"))
            self.wfile.write(b"data: [DONE]\n\n")
            self.wfile.flush()
            return

        payload = {
            "id": "chatcmpl-stub",
            "object": "chat.completion",
            "created": 0,
            "model": body.get("model", "stub-model"),
            "choices": [
                {
                    "index": 0,
                    "message": {"role": "assistant", "content": "hello from stub"},
                    "finish_reason": "stop",
                }
            ],
            "usage": {"prompt_tokens": 1, "completion_tokens": 2, "total_tokens": 3},
        }
        data = json.dumps(payload).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)
        self.wfile.flush()

    def log_message(self, *args):  # noqa: D401 - 静默测试日志
        return


@pytest.fixture()
def fake_model_server():
    server = ThreadingHTTPServer(("127.0.0.1", 0), _FakeModelHandler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        yield f"http://127.0.0.1:{server.server_address[1]}"
    finally:
        server.shutdown()
        thread.join(timeout=5)
