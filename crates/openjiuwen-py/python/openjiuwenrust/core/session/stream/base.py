"""openjiuwenrust.core.session.stream.base — OutputSchema.

Bridged from Rust `session/stream.rs::OutputSchema` (PyOutputSchema). jiuwen_sa
imports it as `from openjiuwen.core.session.stream.base import OutputSchema` and
also `from openjiuwen.core.session.stream import OutputSchema`.
"""
from openjiuwenrust._rust import OutputSchema

__all__ = ["OutputSchema"]
