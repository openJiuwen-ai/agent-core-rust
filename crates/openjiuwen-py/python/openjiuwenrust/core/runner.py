"""openjiuwenrust.core.runner — Runner (class-level resource_mgr singleton).

Mirrors `openjiuwen.core.runner.Runner` where `Runner.resource_mgr` is a class
property used without instantiation (e.g. `Runner.resource_mgr.add_tool(...)`).

Block 2 will add `#[classattr] resource_mgr` on the Rust `Runner` pyclass; until
then `resource_mgr` raises NotImplementedError.
"""
from openjiuwenrust._rust import Runner

# Block 2: add #[classattr] fn resource_mgr() on Rust Runner; then this line
# becomes `Runner.resource_mgr` resolving to the Rust static singleton.
# Until then, accessing Runner.resource_mgr will hit the (absent) classattr.
