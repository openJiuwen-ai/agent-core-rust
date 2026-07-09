"""openjiuwenrust.extensions.a2a - Rust-core-backed A2A extension.

Replaces the pure-Python ``openjiuwen.extensions.a2a`` package (which depends on
``a2a-sdk`` / protobuf / ``openjiuwen.core`` and registers Python drunner
remote-client / server-adapter plugins) with thin re-exports of the Rust core's
built-in A2A capability, exposed via PyO3 as ``openjiuwenrust._rust.A2aClient``.

This package has NO dependency on the Python openjiuwen A2A stack:

* ``A2aClient`` - the Rust core A2A client (LfA2aClient wrapper) bridged through
  PyO3. Methods: ``send_message(request_json, timeout)`` (sync, merged text),
  ``send_streaming(request_json, timeout)`` (async iterator of A2aEvent dicts),
  ``get_task``, ``destroy``, ``endpoint``.
* ``A2ATransformer`` - self-contained dict/SimpleNamespace transformer (see
  ``a2a_transformer.py``) for the Rust client's request JSON + A2aEvent shapes.

The jiuwen_sa rust A2A tool (``src/hupii_agent/tools/rust_a2a_tool.py``) consumes
``A2aClient`` directly; ``A2ATransformer`` is exposed here for symbol parity with
``openjiuwen.extensions.a2a.a2a_transformer`` so ``jiuwen_sa._core`` resolves it
without importing the Python openjiuwen A2A stack.
"""
from openjiuwenrust._rust import A2aClient

from .a2a_transformer import A2ATransformer

__all__ = ["A2aClient", "A2ATransformer"]
