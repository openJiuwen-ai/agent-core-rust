"""openjiuwenrust.core.foundation.llm — LLM message + model config classes.

Bridged from Rust:
  - `foundation/llm/message.rs::{UserMessage, AssistantMessage}` via
    PyUserMessage / PyAssistantMessage (#[pyclass(name=...)]). jiuwen_sa and
    the nav/pc agents construct them via keyword:
    `UserMessage(content=content)`, `AssistantMessage(content=content)`.
  - `ModelClientConfig`, `ModelRequestConfig` (nav/pc build these and pass to
    `ReActAgentConfig(model_client_config=..., model_config_obj=...)`).

nav/pc do `from openjiuwen.core.foundation.llm import ModelRequestConfig,
ModelClientConfig` (+ the message types lazily), so this package must re-export
all four at that exact path under the rust backend.
"""
from openjiuwenrust._rust import (
    AssistantMessage,
    ModelClientConfig,
    ModelRequestConfig,
    UserMessage,
)

__all__ = [
    "AssistantMessage",
    "ModelClientConfig",
    "ModelRequestConfig",
    "UserMessage",
]
