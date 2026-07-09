"""openjiuwenrust.core.foundation.tool.base — Tool ABC shell + ToolCard (block 3, route 3b).

This is the bridge point between Python Tool subclasses and the Rust runner.

Design (route 3b — Python ABC shell + Rust CallbackTool injection):
  - jiuwen_sa subclasses `Tool` (SkillTool/ReadFileTool/CodeTool/A2A tools) and
    overrides `async def invoke(self, inputs, **kwargs)`.
  - `LocalFunction` (also a Tool subclass) wraps a sync Python `func` and its
    `invoke` does `self._func(**inputs)`.
  - When `Runner.resource_mgr.add_tool(tool_instance)` is called, the Python
    adapter wraps the instance into a Rust `CallbackTool` (the callback is
    `tool_instance._rust_invoke`) and registers it in the Rust AbilityManager.
  - The Rust runner calls `CallbackTool::invoke(inputs_value)`, which (via GIL)
    calls `tool_instance._rust_invoke(inputs_dict)` — a SYNC entrypoint that
    runs the (possibly async) `self.invoke(inputs)` and returns a JSON-able dict.

Why a sync `_rust_invoke` entrypoint:
  Rust `CallbackTool::invoke` currently calls back via `call1` (sync, under
  `block_in_place + with_gil`). We avoid PyO3 subclass + native async trampoline
  (the hard part of route 3a) by making the Python side own the sync→async bridge:
  `_rust_invoke` runs the coroutine on a fresh event loop in a worker thread (so
  it never collides with jiuwen_sa's main asyncio loop), blocks until done, and
  returns the result.

`_normalize_tool_output`:
  jiuwen_sa's Tool subclasses return heterogeneous types — `ToolOutput(success,
  data, error)` (skill_tools), `str` (a2a_tool), or plain dicts. Rust expects a
  `serde_json::Value`. We normalize: ToolOutput → {"success","data","error"};
  str → {"content": str}; dict → as-is. The Rust side (`pyvalue_result_to_json`)
  then converts to serde_json::Value.
"""
import asyncio
import inspect
import json
import threading
from abc import ABCMeta, abstractmethod
from typing import Any, AsyncIterator, Dict

from openjiuwenrust._rust import ToolCard

__all__ = ["Tool", "ToolCard"]


def _normalize_tool_output(result: Any) -> Any:
    """Normalize a Tool.invoke return value to a JSON-able Python object."""
    # ToolOutput-shaped (skill_tools): has success/data/error attrs
    if hasattr(result, "success") and hasattr(result, "error"):
        return {
            "success": bool(getattr(result, "success", False)),
            "data": getattr(result, "data", None),
            "error": getattr(result, "error", None),
        }
    # plain dict — pass through
    if isinstance(result, dict):
        return result
    # str / other primitives — wrap so Rust sees structured content
    if isinstance(result, str):
        return {"content": result}
    # fallback: let Rust side's pyvalue_result_to_json handle it
    return result


def _run_maybe_async(coro_or_value: Any) -> Any:
    """Run a coroutine to completion on a fresh loop in a worker thread.

    Rust calls `_rust_invoke` under `block_in_place + with_gil` inside the tokio
    runtime. jiuwen_sa's main asyncio loop may be running, so `asyncio.run` or
    `run_until_complete` on the main loop would fail ("loop already running").
    A dedicated worker thread with its own event loop sidesteps this cleanly.
    If the value isn't a coroutine, return it unchanged.
    """
    if not inspect.iscoroutine(coro_or_value):
        return _normalize_tool_output(coro_or_value)

    result_box: Dict[str, Any] = {}

    def _runner():
        loop = asyncio.new_event_loop()
        try:
            asyncio.set_event_loop(loop)
            result_box["value"] = loop.run_until_complete(coro_or_value)
        except Exception as e:  # noqa: BLE001 — surface to Rust as error
            result_box["error"] = e
        finally:
            loop.close()

    t = threading.Thread(target=_runner, daemon=True)
    t.start()
    t.join()

    if "error" in result_box:
        # Re-raise so CallbackTool sees an exception → ToolExecutionError
        raise result_box["error"]
    return _normalize_tool_output(result_box["value"])


class _ToolMeta(ABCMeta):
    """Match Python core's _ToolMeta shape (metaclass presence for parity)."""
    pass


class Tool(metaclass=_ToolMeta):
    """Tool ABC shell. Subclass and override `invoke` (and optionally `stream`).

    The Rust runner never calls `invoke` directly — it calls `_rust_invoke`
    (sync), which runs `invoke` (possibly async) on a worker-thread loop.
    """

    def __init__(self, card: ToolCard):
        if card is None:
            raise ValueError("Tool card is None")
        # ToolCard.id check — Rust ToolCard enforces non-empty id at construction,
        # but we double-check for parity with the Python core's validation.
        if not getattr(card, "id", ""):
            raise ValueError("Tool card.id is empty")
        self._card = card

    @property
    def card(self) -> ToolCard:
        return self._card

    @abstractmethod
    async def invoke(self, inputs: Dict[str, Any], **kwargs) -> Any:
        """Execute the tool. Override in subclass. May be async (usual) or sync."""
        ...

    @abstractmethod
    async def stream(self, inputs: Dict[str, Any], **kwargs) -> AsyncIterator[Any]:
        """Stream incremental results. Override if streaming is needed."""
        ...
        yield  # pragma: no cover  (make it an async generator for ABC parity)

    # ------------------------------------------------------------------
    # Rust-facing sync entrypoint
    # ------------------------------------------------------------------
    def _rust_invoke(self, inputs: Any) -> Any:
        """Sync entrypoint called by Rust CallbackTool under GIL.

        `inputs` is a dict (LLM tool-call args). Runs `self.invoke(inputs)` —
        async coroutines are pumped on a worker-thread event loop. Returns a
        JSON-able dict (normalized from ToolOutput/str/dict).
        """
        # inputs from Rust is a Python dict already (json_value_to_pydict).
        # If it arrives as a JSON string (defensive), parse it.
        if isinstance(inputs, str):
            try:
                inputs = json.loads(inputs)
            except (json.JSONDecodeError, TypeError):
                inputs = {"_raw": inputs}
        if not isinstance(inputs, dict):
            inputs = {"_raw": inputs}

        try:
            result = self.invoke(inputs)
            return _run_maybe_async(result)
        except Exception as e:  # noqa: BLE001
            # Surface a structured error so Rust wraps it as ToolExecutionError
            return {"success": False, "error": f"{type(e).__name__}: {e}"}
