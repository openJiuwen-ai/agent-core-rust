"""
JiuwenPC module - openjiuwen ReActAgent for PC desktop control tasks.

Specialized agent for system control, command execution, and GUI automation.
Uses OpenAI-compatible API for model calls.
"""

from .agent import JiuwenPCAgent, create_jiuwen_pc_agent
from .a2a_server import create_pc_a2a_server

__all__ = ["JiuwenPCAgent", "create_jiuwen_pc_agent", "create_pc_a2a_server"]