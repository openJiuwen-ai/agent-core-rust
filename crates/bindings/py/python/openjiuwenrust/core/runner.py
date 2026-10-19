"""openjiuwenrust.core.runner — Runner facade (config + start + resource_mgr).

Mirrors ``openjiuwen.core.runner.Runner`` as the demo uses it:

  - ``Runner.resource_mgr`` — class-level attribute for tool/sys-op registration
    (``add_tool`` / ``add_sys_operation`` / ``get_sys_operation``). Lives on
    the Rust ``PyRunner``; re-exported as a class attribute.
  - ``Runner.set_config(runner_config)`` — set the process-global runner config
    (sync; delegates to the Rust ``PyRunner.set_config``).
  - ``await Runner.start()`` — initialize the process-default checkpointer from
    the configured ``checkpointer_config``. The Rust ``PyRunner.start`` is sync
    (the underlying ``Runner::start`` just sets a flag + builds the checkpointer
    via ``CheckpointerFactory::create``); this facade wraps it in a coroutine so
    ``await Runner.start()`` — the call shape every demo service uses — works
    identically on the python and rust backends.

## Why a facade (not direct re-export)
The Rust ``PyRunner`` is not subclassable from Python, and its constructor
arguments use Rust-legal names (``type_`` because ``type`` is a Rust keyword).
The demo builds configs with the python-native keyword ``type=`` (e.g.
``CheckpointerConfig(type="persistence", conf={...})``), so
``CheckpointerConfig`` / ``RunnerConfig`` are wrapped in pure-Python facade
classes here that accept the python-native keywords and delegate to the Rust
pyclasses. ``Runner`` itself is a facade so ``start`` can be a coroutine.
"""
from __future__ import annotations

import asyncio
from typing import Any, Optional

from openjiuwenrust._rust import Runner as _RustRunner
from openjiuwenrust._rust import (
    RunnerConfig as _RustRunnerConfig,
    CheckpointerConfig as _RustCheckpointerConfig,
)

__all__ = ["Runner", "RunnerConfig", "CheckpointerConfig"]


class CheckpointerConfig:
    """Pure-Python facade over the Rust ``PyCheckpointerConfig``.

    Accepts the python-native ``type=`` / ``conf=`` keywords (the demo's call
    shape) and holds a Rust ``PyCheckpointerConfig`` instance for
    ``RunnerConfig.set_config`` to flatten. ``type`` is exposed via a
    ``type`` property (not ``type_``) to match the openjiuwen API; ``conf`` is a
    plain attribute.
    """

    def __init__(self, type: str = "in_memory", conf: Optional[dict] = None) -> None:  # noqa: A002 (shadowing builtin `type` is the API)
        self._rust = _RustCheckpointerConfig(type, conf)

    @property
    def type(self) -> str:  # noqa: A003 (shadowing builtin `type` is the API)
        return self._rust.type_

    @type.setter
    def type(self, value: str) -> None:
        self._rust.type_ = value

    @property
    def conf(self) -> Any:
        return self._rust.conf

    @conf.setter
    def conf(self, value: Any) -> None:
        self._rust.conf = value

    def __repr__(self) -> str:
        return f"CheckpointerConfig(type={self.type!r}, conf={self.conf!r})"


class RunnerConfig:
    """Pure-Python facade over the Rust ``PyRunnerConfig``.

    Accepts the python-native keywords the demo uses (``distributed_mode``,
    ``checkpointer_config``) and holds a Rust ``PyRunnerConfig`` instance for
    ``Runner.set_config`` to flatten.
    """

    def __init__(
        self,
        distributed_mode: bool = True,
        checkpointer_config: Optional[CheckpointerConfig] = None,
    ) -> None:
        # ``Runner.set_config`` expects a Rust ``PyRunnerConfig``; build one
        # from the facade fields. If a facade ``CheckpointerConfig`` was passed,
        # unwrap its Rust inner (the only shape set_config knows how to flatten).
        rust_cc: Optional[Any] = None
        if checkpointer_config is not None:
            if isinstance(checkpointer_config, CheckpointerConfig):
                rust_cc = checkpointer_config._rust
            else:
                # Already a Rust PyCheckpointerConfig (e.g. from code that
                # constructed it directly) — pass through.
                rust_cc = checkpointer_config
        self._rust = _RustRunnerConfig(distributed_mode, rust_cc)

    @property
    def distributed_mode(self) -> bool:
        return self._rust.distributed_mode

    @distributed_mode.setter
    def distributed_mode(self, value: bool) -> None:
        self._rust.distributed_mode = value

    @property
    def checkpointer_config(self) -> Any:
        return self._rust.checkpointer_config

    @checkpointer_config.setter
    def checkpointer_config(self, value: Any) -> None:
        self._rust.checkpointer_config = value

    def __repr__(self) -> str:
        return (
            f"RunnerConfig(distributed_mode={self.distributed_mode!r}, "
            f"checkpointer_config={self.checkpointer_config!r})"
        )


class Runner:
    """Python facade over the Rust ``PyRunner`` singleton.

    Class-level usage mirrors the python openjiuwen ``Runner``: callers do
    ``Runner.set_config(...)`` / ``await Runner.start()`` /
    ``Runner.resource_mgr.add_tool(...)`` without instantiating Runner. The
    facade forwards to the Rust class methods and wraps ``start`` in a
    coroutine.
    """

    # Re-export the Rust resource_mgr singleton (a #[classattr] on PyRunner).
    resource_mgr = _RustRunner.resource_mgr

    @staticmethod
    def set_config(runner_config: "RunnerConfig") -> None:
        """Set the process-global runner config (delegates to Rust PyRunner)."""
        _RustRunner.set_config(runner_config._rust)

    @staticmethod
    def start() -> Any:
        """Initialize the process-default checkpointer.

        Returns an awaitable so ``await Runner.start()`` works on both backends
        (the python openjiuwen ``Runner.start`` is an async def). The Rust
        ``PyRunner.start`` is sync + infallible; this facade wraps it in a
        coroutine so the await semantics match the python backend (and leaves
        room for future async initialization).
        """

        async def _start_coro() -> None:
            _RustRunner.start()

        return _start_coro()
