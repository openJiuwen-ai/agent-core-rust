"""`openjiuwen.core.runner.drunner.remote_client` bindings."""

import asyncio
import json

from .._rust import (
    CallbackFramework,
    LocalFunction,
    PromptTemplate,
    ReActAgent,
    ResourceMgr,
    Runner,
    Tool,
    ToolCard,
    create_remote_client,
    register_remote_client,
    remote_client_invoke,
    remote_client_start,
    remote_client_stop,
)

__all__ = [
    "CallbackFramework",
    "LocalFunction",
    "PromptTemplate",
    "ReActAgent",
    "ResourceMgr",
    "Runner",
    "Tool",
    "ToolCard",
    "create_remote_client",
    "deserialize_message_from_stream",
    "register_remote_client",
    "remote_client_invoke",
    "remote_client_start",
    "remote_client_stop",
    "serialize_message_to_stream",
]


async def serialize_message_to_stream(message, writer=None) -> bytes:
    """Serialize one protocol message and optionally write it to a stream."""
    data = (json.dumps(message, ensure_ascii=False) + "\n").encode("utf-8")
    if writer is not None:
        writer.write(data)
        drain = getattr(writer, "drain", None)
        if callable(drain):
            await drain()
    await asyncio.sleep(0)
    return data


async def deserialize_message_from_stream(reader):
    """Read one protocol message from a stream, skipping non-protocol lines."""
    while True:
        line = await reader.readline()
        if not line:
            return None
        try:
            return json.loads(line.decode("utf-8").rstrip("\n"))
        except Exception:
            continue
