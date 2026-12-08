"""`openjiuwen.extensions.a2a` bindings."""

from .._rust import (
    A2aClient,
    A2aServerAdapter,
    create_a2a_remote_client,
    create_a2a_server_adapter,
)

__all__ = [
    "A2aClient",
    "A2aServerAdapter",
    "create_a2a_remote_client",
    "create_a2a_server_adapter",
]
