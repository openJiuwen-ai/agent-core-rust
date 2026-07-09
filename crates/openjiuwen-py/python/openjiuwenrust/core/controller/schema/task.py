"""openjiuwenrust.core.controller.schema.task — TaskStatus.

Bridged from Rust (PyTaskStatus). jiuwen_sa imports:
    from openjiuwen.core.controller.schema.task import TaskStatus
and uses it as `TaskStatus.COMPLETED` (enum member access). Rust PyTaskStatus has
a `.value` getter returning the string form ("completed" etc.), matching the
Python shape.
"""
from openjiuwenrust._rust import TaskStatus

__all__ = ["TaskStatus"]
