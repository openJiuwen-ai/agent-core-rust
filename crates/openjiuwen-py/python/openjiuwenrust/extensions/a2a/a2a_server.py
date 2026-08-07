"""openjiuwenrust.extensions.a2a.a2a_server — Rust-backed A2A server.

Thin Python shim around ``openjiuwenrust._rust.A2aServer`` (the PyO3 class
defined in ``crates/openjiuwen-py/src/a2a_server.rs``) that mirrors the
pure-Python ``openjiuwen.extensions.a2a.a2a_server.A2AServer`` constructor
signature nav/pc already use:

    A2AServer(agent_card=..., adapter_id=..., invoke_handler=...,
              stream_handler=..., interface_url=..., protocol_binding="JSONRPC",
              rpc_url="/a2a/jsonrpc/")

so demo_py's ``create_*_a2a_server()`` is byte-for-byte identical under both
backends — only the import source switches (via the package's ``_core`` facade).

What it does NOT do:
  - No uvicorn / FastAPI / a2a-sdk / protobuf — the rust axum server
    (``openjiuwen_core::extension::a2a::server::serve_with_shutdown``) owns the
    listener + JSON-RPC router + agent-card route directly.
  - No REST/gRPC transport (rust server is JSON-RPC only, matching nav/pc use).

Card JSON assembly: the python ``AgentCard`` is a pydantic ``BaseCard`` with
``id/name/description`` (+ optional ``interface_url``); the rust
``build_card_from_json`` needs ``name``/``description`` and either
``supportedInterfaces:[{url,protocolBinding}]`` or a bare ``endpoint``. We
synthesize that from the card + the ``interface_url`` passed to the ctor (nav/pc
pass ``http://127.0.0.1:{port}/a2a/jsonrpc/``). The rust server binds 0.0.0.0
(overridable via the config json's ``host``) — so the published ``interface_url``
(127.0.0.1) and the listen address (0.0.0.0) are intentionally separate, same
as the pure-python server.

Handler invocation: the rust executor calls back into ``invoke_handler`` /
``stream_handler`` under the GIL (one per inbound JSON-RPC request), driving
python async via ``pyo3_asyncio`` (see the rust module doc for the async
bridge). Handlers are ordinary python ``async`` callables returning
``AgentResult`` / ``AsyncIterator[AgentResult]`` — exactly the shapes
nav/pc already define. No handler changes required.
"""
from __future__ import annotations

import asyncio
import json
from collections.abc import AsyncIterator, Awaitable, Callable
from typing import Any, Optional

from openjiuwenrust._rust import A2aServer as _RustA2aServer

# Match the pure-python A2AServer's exported handler type aliases (nav/pc don't
# import these, but other callers might — keep the names for parity).
A2AInvokeHandler = Callable[[dict[str, Any]], Awaitable[Any]]
A2AStreamHandler = Callable[[dict[str, Any]], AsyncIterator[Any]]


def _agent_card_json(agent_card: Any, interface_url: Optional[str]) -> str:
    """Build the JSON the rust ``build_card_from_json`` expects from a python
    ``AgentCard`` (+ the published ``interface_url``).

    The card's own ``interface_url`` (if set on the card) wins; otherwise the
    ctor argument is used. ``endpoint`` is emitted as a fallback for the rust
    parser's single-endpoint convenience path.
    """
    # Prefer the card's pydantic dump; fall back to a minimal dict for non-
    # pydantic card-like objects (defensive).
    try:
        d = json.loads(agent_card.model_dump_json())
    except Exception:
        d = {
            "name": getattr(agent_card, "name", "agent"),
            "description": getattr(agent_card, "description", ""),
            "id": getattr(agent_card, "id", None),
        }

    name = d.get("name") or "agent"
    description = d.get("description") or ""
    endpoint = interface_url or d.get("interface_url")
    out: dict[str, Any] = {"name": name, "description": description}
    if endpoint:
        out["supportedInterfaces"] = [
            {"url": endpoint, "protocolBinding": "JSONRPC"}
        ]
        out["endpoint"] = endpoint  # fallback path the rust parser also accepts
    return json.dumps(out, ensure_ascii=False)


class A2AServer:
    """Rust-backed A2A server — drop-in for ``openjiuwen...A2AServer``.

    Construction parses the card + config but does NOT bind (the rust
    ``PyA2aServer::new`` does the parse + addr resolution). ``start()`` spawns
    the axum server on the shared tokio runtime; ``stop()`` drains it.
    """

    def __init__(
        self,
        *,
        agent_card: Any,
        adapter_id: str = "openjiuwen-a2a-agent",
        invoke_handler: Optional[A2AInvokeHandler] = None,
        stream_handler: Optional[A2AStreamHandler] = None,
        interface_url: Optional[str] = None,
        protocol_binding: str = "JSONRPC",
        rpc_url: str = "/a2a/jsonrpc/",
        rest_url: str = "/a2a/rest",
        core_backend: Optional[str] = None,
    ) -> None:
        if protocol_binding.upper() != "JSONRPC":
            raise ValueError(
                f"Rust A2A server only supports JSONRPC transport (got {protocol_binding!r})"
            )
        if invoke_handler is None and stream_handler is None:
            raise ValueError(
                "A2AServer: at least one of invoke_handler / stream_handler must be set"
            )
        self.adapter_id = adapter_id
        self._interface_url = interface_url or getattr(agent_card, "interface_url", None)
        self._rpc_url = rpc_url
        self._card_json = _agent_card_json(agent_card, self._interface_url)
        self._invoke_handler = invoke_handler
        self._stream_handler = stream_handler
        # core_backend ("python"/"rust") served at GET /health so the WebUI can
        # badge nav/pc with which core the server runs on (mirrors jiuwen_sa's
        # /health). This shim lives in the ``openjiuwenrust`` package, so it only
        # loads under the rust backend — hard-default to "rust" (no need to read
        # src.config here; reaching this code path means the rust core is in use).
        self._core_backend = core_backend or "rust"
        # Rust server is built lazily on start() so host/port can be passed then;
        # store None here. Kept as a real attribute so `getattr` works pre-start.
        self._server: Optional[_RustA2aServer] = None

    def _build_config_json(self, host: str, port: int) -> str:
        return json.dumps(
            {"host": host, "port": port, "rpc_url": self._rpc_url},
            ensure_ascii=False,
        )

    async def start(
        self,
        *,
        host: str = "127.0.0.1",
        port: int = 8000,
        log_level: str = "warning",
    ) -> None:
        """Launch the A2A server runtime (non-blocking bind + serve)."""
        cfg = self._build_config_json(host, port)
        self._server = _RustA2aServer(
            self._card_json,
            cfg,
            self._invoke_handler,
            self._stream_handler,
            self._core_backend,
        )
        # Capture the running event loop NOW (on the python main loop) and pass
        # it to the rust start(): the axum handler runs on a tokio task with no
        # python loop, so the rust executor drives the python async handlers on
        # THIS loop via asyncio.run_coroutine_threadsafe. (start() itself runs
        # under run_in_executor below, so it can't call get_running_loop itself.)
        loop = asyncio.get_running_loop()
        # Rust start() is a sync PyO3 method — it spawns the axum serve task on
        # the shared tokio runtime and returns immediately. Run it in an
        # executor thread so we don't block the python loop while binding.
        await loop.run_in_executor(None, self._server.start, loop)

    async def stop(self) -> None:
        """Shut down the running A2A server runtime."""
        srv = self._server
        if srv is None:
            return
        loop = asyncio.get_running_loop()
        await loop.run_in_executor(None, srv.stop)
        self._server = None

    # API parity with the pure-python server (callers may reach for build_app;
    # not applicable to the rust server — no FastAPI app exists).
    def build_app(self):  # pragma: no cover - parity stub
        raise NotImplementedError(
            "Rust-backed A2AServer exposes no FastAPI app (axum owns the router)"
        )
