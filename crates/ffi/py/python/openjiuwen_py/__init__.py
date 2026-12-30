"""Python-facing layer over the Rust core FFI (``crates/ffi/py``).

Each subpackage mirrors one Rust source module under ``crates/ffi/py/src`` and
re-exports only that module's bindings:

- ``common``       ↔ ``src/common.rs``
- ``context``      ↔ ``src/context.rs``
- ``graph``        ↔ ``src/graph.rs``
- ``memory``       ↔ ``src/memory.rs``
- ``model``        ↔ ``src/model.rs``
- ``multi_agent``  ↔ ``src/multi_agent.rs``
- ``react``        ↔ ``src/react.rs``
- ``session``      ↔ ``src/session.rs``
- ``single_agent`` ↔ ``src/session.rs`` (single-agent carriers)
- ``skills``       ↔ ``src/skills.rs``
- ``store``        ↔ ``src/store.rs``
- ``sysop``        ↔ ``src/sysop.rs``
- ``tool``         ↔ ``src/tool.rs``
- ``workflow``     ↔ ``src/workflow.rs``
"""

from . import (  # noqa: F401
    a2a,
    common,
    context,
    graph,
    memory,
    model,
    multi_agent,
    react,
    runner,
    session,
    single_agent,
    skills,
    store,
    sysop,
    tool,
    workflow,
)
from ._rust import version
from .a2a import *  # noqa: F401,F403
from .common import *  # noqa: F401,F403
from .context import *  # noqa: F401,F403
from .graph import *  # noqa: F401,F403
from .memory import *  # noqa: F401,F403
from .model import *  # noqa: F401,F403
from .multi_agent import *  # noqa: F401,F403
from .react import *  # noqa: F401,F403
from .runner import *  # noqa: F401,F403
from .session import *  # noqa: F401,F403
from .single_agent import *  # noqa: F401,F403
from .skills import *  # noqa: F401,F403
from .store import *  # noqa: F401,F403
from .sysop import *  # noqa: F401,F403
from .tool import (  # noqa: F401
    LocalFunction,
    Tool,
    ToolCard,
    ToolExposure,
    ToolOutput,
    default_client_output,
    is_client_tool,
)
from .workflow import *  # noqa: F401,F403

__all__ = ["version",
           "a2a", "common", "context", "graph", "memory", "model",
           "multi_agent", "react", "runner", "session", "single_agent", "skills", "store", "sysop",
           "tool", "workflow"]
for _module in (a2a, common, context, graph, memory, model,
                multi_agent, react, runner, session, single_agent, skills, store, sysop, tool,
                workflow):
    for _name in getattr(_module, "__all__", ()):
        if _name not in __all__:
            __all__.append(_name)
del _module, _name
