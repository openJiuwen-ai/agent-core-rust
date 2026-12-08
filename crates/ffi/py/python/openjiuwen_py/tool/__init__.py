"""`openjiuwen.core.foundation.tool` bindings."""

from .._rust import default_client_output, is_client_tool

__all__ = ["default_client_output", "is_client_tool", "tool"]


def tool(func=None, **metadata):
    """Mark a function as a tool (Python-side decorator parity)."""

    def decorate(fn):
        fn.__tool__ = {"name": metadata.get("name", fn.__name__), **metadata}
        return fn

    return decorate(func) if callable(func) else decorate
