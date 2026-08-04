"""
JiuwenNav module - openjiuwen ReActAgent for Navigation tasks.

Specialized agent for web navigation and browsing tasks.
Uses OpenAI-compatible API for model calls.
"""

from .agent import JiuwenNavAgent, create_jiuwen_nav_agent
from .a2a_server import create_nav_a2a_server

__all__ = ["JiuwenNavAgent", "create_jiuwen_nav_agent", "create_nav_a2a_server"]