"""openjiuwenrust.core.common.exception.codes — StatusCode.

Bridged from Rust (PyStatusCode enum). jiuwen_sa imports:
    from openjiuwen.core.common.exception.codes import StatusCode
and uses `StatusCode.SUCCESS.code` (attribute access returning the int code).

Block 2 caveat: Rust PyStatusCode is a plain enum (Success=0) with NO `.code`
attribute. Block 2 must add a `#[getter] fn code(&self) -> i64` to PyStatusCode
(or wrap it here) so `StatusCode.SUCCESS.code` works. Until then, this re-export
is here so imports don't fail, but `.code` access will raise AttributeError.
"""
from openjiuwenrust._rust import StatusCode

__all__ = ["StatusCode"]
