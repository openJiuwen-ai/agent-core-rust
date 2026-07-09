"""openjiuwenrust.core.foundation.llm — UserMessage, AssistantMessage.

Bridged from Rust `foundation/llm/message.rs::{UserMessage, AssistantMessage}`
via PyUserMessage / PyAssistantMessage (registered as Python `UserMessage` /
`AssistantMessage` via #[pyclass(name=...)]). jiuwen_sa constructs them via
keyword: `UserMessage(content=content)`, `AssistantMessage(content=content)`.
"""
from openjiuwenrust._rust import UserMessage, AssistantMessage

__all__ = ["UserMessage", "AssistantMessage"]
