"""
Simplified skill tools for jiuwen_sa — no harness dependency.

Provides: SkillTool (view skill contents), ReadFileTool (read files),
          CodeTool (execute code). Uses sys_operation for actual operations.
"""

import json
import yaml
from pathlib import Path
from typing import Any, Dict, List, Optional
from collections.abc import AsyncIterator as AbcAsyncIterator

from src.jiuwen_sa._core import (
    Tool,
    ToolCard,
    SysOperation,
    OperationMode,
    StatusCode,
    get_cwd,
)

SKILLS_DIR = Path.home() / ".jiuwen_agents" / "skills"


# ---------- ToolOutput (replaces harness ToolOutput) ----------

class ToolOutput:
    """Simple result container for tool invocations."""
    def __init__(self, success: bool, data: Any = None, error: Optional[str] = None):
        self.success = success
        self.data = data
        self.error = error

    def __str__(self):
        if self.success:
            if isinstance(self.data, dict):
                return json.dumps(self.data, ensure_ascii=False)
            return str(self.data)
        return f"Error: {self.error}"


# ---------- Skill discovery ----------

def discover_skills(skills_dir: Path = SKILLS_DIR) -> List[Dict[str, Any]]:
    """Discover valid skills from skills directory."""
    if not skills_dir.exists():
        return []

    skills = []
    for skill_dir in skills_dir.iterdir():
        if not skill_dir.is_dir() or skill_dir.name.startswith('_') or skill_dir.name.startswith('.'):
            continue

        skill_md = skill_dir / "SKILL.md"
        if not skill_md.exists():
            continue

        description = ""
        try:
            content = skill_md.read_text(encoding="utf-8")
            if content.startswith("---"):
                end_idx = content.find("---", 3)
                if end_idx != -1:
                    yaml_text = content[3:end_idx].strip()
                    yaml_data = yaml.safe_load(yaml_text)
                    if yaml_data and "description" in yaml_data:
                        description = str(yaml_data["description"])
        except Exception:
            description = f"Skill at {skill_dir}"

        skills.append({
            "name": skill_dir.name,
            "description": description,
            "directory": str(skill_dir),
        })

    return skills


# ---------- SkillTool ----------

class SkillTool(Tool):
    """View the skill contents of a certain skill."""

    def __init__(self, operation: SysOperation):
        tool_card = ToolCard(
            id="skill_tool",
            name="skill_tool",
            description=(
                "查看某个技能的详细内容。提供技能名称即可获取该技能的 SKILL.md 文件内容，"
                "包括技能描述、使用说明和示例代码。"
            ),
            input_params={
                "type": "object",
                "properties": {
                    "skill_name": {
                        "type": "string",
                        "description": "技能名称，如 'python_coding'、'data_analysis'",
                    },
                    "relative_file_path": {
                        "type": "string",
                        "description": "技能目录内的相对文件路径，默认为 SKILL.md",
                    },
                },
                "required": ["skill_name"],
            },
        )
        super().__init__(tool_card)
        self.operation = operation

    async def invoke(self, inputs: Dict[str, Any], **kwargs) -> ToolOutput:
        skill_name = str(inputs.get("skill_name", "") or "").strip()
        relative_file_path = str(inputs.get("relative_file_path") or "SKILL.md").strip()

        try:
            skills = discover_skills()
            skill = None
            for s in skills:
                if s["name"] == skill_name:
                    skill = s
                    break

            if not skill:
                return ToolOutput(success=False, error=f"Skill not found: {skill_name}")

            file_path = str(Path(skill["directory"]) / relative_file_path)
            result = await self.operation.fs().read_file(file_path)
            if result.code != StatusCode.SUCCESS.code:
                return ToolOutput(success=False, error=result.message)

            content = result.data.content
            if isinstance(content, bytes):
                content = content.decode("utf-8", errors="replace")

            return ToolOutput(
                success=True,
                data={
                    "skill_directory": skill["directory"],
                    "skill_content": content,
                },
            )

        except Exception as exc:
            return ToolOutput(success=False, error=str(exc))

    async def stream(self, inputs: Dict[str, Any], **kwargs) -> AbcAsyncIterator[Any]:
        result = await self.invoke(inputs, **kwargs)
        yield str(result)


# ---------- ReadFileTool ----------

class ReadFileTool(Tool):
    """Read file content from local filesystem."""

    MAX_SIZE_BYTES = 256 * 1024

    def __init__(self, operation: SysOperation):
        tool_card = ToolCard(
            id="read_file",
            name="read_file",
            description=(
                "读取文件内容。支持文本文件、代码文件等。返回文件内容（带行号）。"
                "路径可以是绝对路径或相对于工作目录的路径。"
            ),
            input_params={
                "type": "object",
                "properties": {
                    "file_path": {
                        "type": "string",
                        "description": "要读取的文件路径",
                    },
                },
                "required": ["file_path"],
            },
        )
        super().__init__(tool_card)
        self.operation = operation

    @staticmethod
    def is_read_only() -> bool:
        return True

    async def invoke(self, inputs: Dict[str, Any], **kwargs) -> ToolOutput:
        file_path = str(inputs.get("file_path", "") or "").strip()

        try:
            result = await self.operation.fs().read_file(file_path)
            if result.code != StatusCode.SUCCESS.code:
                return ToolOutput(success=False, error=result.message)

            content = result.data.content
            if isinstance(content, bytes):
                content = content.decode("utf-8", errors="replace")

            line_count = len(content.splitlines()) if content else 0

            # Add line numbers like cat -n
            if content and line_count > 0:
                numbered_lines = []
                for idx, line in enumerate(content.splitlines(), 1):
                    numbered_lines.append(f"{idx:>6}\t{line}")
                numbered_content = "\n".join(numbered_lines)
            else:
                numbered_content = content

            return ToolOutput(
                success=True,
                data={
                    "content": numbered_content,
                    "line_count": line_count,
                    "source_path": file_path,
                },
            )

        except Exception as exc:
            return ToolOutput(success=False, error=str(exc))

    async def stream(self, inputs: Dict[str, Any], **kwargs) -> AbcAsyncIterator[Any]:
        result = await self.invoke(inputs, **kwargs)
        yield str(result)


# ---------- CodeTool ----------

class CodeTool(Tool):
    """Execute code in a sandboxed environment."""

    def __init__(self, operation: SysOperation):
        tool_card = ToolCard(
            id="execute_code",
            name="execute_code",
            description=(
                "执行代码片段并返回输出结果。支持 Python 和其他编程语言。"
                "代码在沙箱环境中运行，有超时限制。"
            ),
            input_params={
                "type": "object",
                "properties": {
                    "code": {
                        "type": "string",
                        "description": "要执行的代码片段",
                    },
                    "language": {
                        "type": "string",
                        "description": "编程语言，默认 python",
                        "enum": ["python", "javascript", "bash"],
                    },
                    "timeout": {
                        "type": "integer",
                        "description": "超时秒数，默认 300",
                    },
                },
                "required": ["code"],
            },
        )
        super().__init__(tool_card)
        self.operation = operation

    @staticmethod
    def _resolve_timeout(raw_value: Any, default: int = 300) -> int:
        try:
            timeout = int(raw_value)
        except (TypeError, ValueError):
            timeout = default
        return max(1, timeout)

    async def invoke(self, inputs: Dict[str, Any], **kwargs) -> ToolOutput:
        code = inputs.get("code")
        language = inputs.get("language", "python")
        timeout = self._resolve_timeout(inputs.get("timeout", 300))

        exec_kwargs: Dict[str, Any] = {"language": language, "timeout": timeout}
        if self.operation.mode == OperationMode.LOCAL:
            exec_kwargs["cwd"] = get_cwd()

        res = await self.operation.code().execute_code(code, **exec_kwargs)
        if res.code != StatusCode.SUCCESS.code:
            return ToolOutput(success=False, error=res.message)

        exit_code = res.data.exit_code if res.data else -1
        stdout = res.data.stdout if res.data else ""
        stderr = res.data.stderr if res.data else ""

        return ToolOutput(
            success=(exit_code == 0),
            data={
                "stdout": stdout,
                "stderr": stderr,
                "exit_code": exit_code,
            },
            error=stderr if exit_code != 0 else None,
        )

    async def stream(self, inputs: Dict[str, Any], **kwargs) -> AbcAsyncIterator[Any]:
        result = await self.invoke(inputs, **kwargs)
        yield str(result)


# ---------- Factory ----------

def create_skill_tools(sys_operation_id: Optional[str] = None) -> List[Tool]:
    """Create skill-related tools (SkillTool, ReadFileTool, CodeTool)."""
    # Get sys_operation from Runner.resource_mgr
    from src.jiuwen_sa._core import Runner

    if sys_operation_id:
        operation = Runner.resource_mgr.get_sys_operation(sys_operation_id)
    else:
        # Create default local sys_operation
        from src.jiuwen_sa._core import SysOperationCard, LocalWorkConfig
        sysop_card = SysOperationCard(
            mode=OperationMode.LOCAL,
            work_config=LocalWorkConfig(work_dir=None),
        )
        Runner.resource_mgr.add_sys_operation(sysop_card)
        operation = Runner.resource_mgr.get_sys_operation(sysop_card.id)

    if operation is None:
        from src.jiuwen_sa._core import SysOperationCard, LocalWorkConfig
        sysop_card = SysOperationCard(
            mode=OperationMode.LOCAL,
            work_config=LocalWorkConfig(work_dir=None),
        )
        Runner.resource_mgr.add_sys_operation(sysop_card)
        operation = Runner.resource_mgr.get_sys_operation(sysop_card.id)

    return [
        SkillTool(operation),
        ReadFileTool(operation),
        CodeTool(operation),
    ]