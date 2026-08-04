"""
Bash tool for jiuwen_pc - python openjiuwen.

Local copy, deliberately decoupled from jiuwen_sa's backend-switched bash_tool
(``src.jiuwen_sa.tools.bash_tool`` imports ``ToolCard``/``LocalFunction`` from
``jiuwen_sa._core``, which resolves to the **rust** kernel when
``agent_core_backend: rust``). jiuwen_pc always runs on the python openjiuwen
kernel, so it must NOT inherit that switch - this copy pins python openjiuwen
directly, so the sa rust switch can never leak into pc.

Provides bash command execution capability for ReActAgent.
"""

import subprocess
import logging
from typing import Dict, Any

# Import openjiuwen tool classes (python - never the rust-switched _core)
from openjiuwen.core.foundation.tool.base import ToolCard
from openjiuwen.core.foundation.tool.function.function import LocalFunction

logger = logging.getLogger(__name__)

# Dangerous commands blocklist
BLOCKED_COMMANDS = {
    "rm -rf /",
    "rm -rf /*",
    "mkfs",
    "dd if=/dev/zero",
    "chmod -R 777 /",
    ":(){ :|:& };:",
}


def bash_execute(command: str, timeout: int = 30) -> str:
    """
    Execute a bash command and return result.

    Args:
        command: The bash command to execute
        timeout: Maximum execution time in seconds

    Returns:
        Command output or error message
    """
    # Security check
    cmd_lower = command.lower().strip()
    for blocked in BLOCKED_COMMANDS:
        if blocked in cmd_lower:
            return f"Error: Command blocked for safety: {command}"

    try:
        logger.info(f"Executing bash: {command}")

        result = subprocess.run(
            command,
            shell=True,
            capture_output=True,
            text=True,
            timeout=timeout,
        )

        output = result.stdout
        error = result.stderr
        exit_code = result.returncode

        if exit_code == 0:
            return output if output else "(command executed successfully, no output)"
        else:
            return f"Error (exit code {exit_code}): {error}\nOutput: {output}"

    except subprocess.TimeoutExpired:
        return f"Error: Command timed out after {timeout} seconds"
    except Exception as e:
        return f"Error: {str(e)}"


def create_bash_tool() -> LocalFunction:
    """
    Create bash tool for openjiuwen ReActAgent.

    Returns:
        LocalFunction tool instance
    """
    card = ToolCard(
        id="bash_tool",
        name="bash",
        description="Execute bash shell commands on the local system. Use for file operations, system info, running scripts, etc.",
        input_params={
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "The bash command to execute, e.g. 'ls -la', 'df -h', 'cat file.txt'"
                },
                "timeout": {
                    "type": "integer",
                    "description": "Optional timeout in seconds (default 30)",
                    "default": 30
                }
            },
            "required": ["command"]
        }
    )

    return LocalFunction(card=card, func=bash_execute)
