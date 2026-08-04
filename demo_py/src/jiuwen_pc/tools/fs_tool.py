"""
File system tools for jiuwen_pc — directory ops, file read/write, file metadata.

Uses os, pathlib, shutil for local filesystem operations.
All tools are LocalFunction (sync call, simple string return).
"""

import csv
import json
import logging
import os
import shutil
from pathlib import Path
from typing import Any


from openjiuwen.core.foundation.tool.base import ToolCard
from openjiuwen.core.foundation.tool.function.function import LocalFunction

logger = logging.getLogger(__name__)

# ─── Directory operations ──────────────────────────────────────

def fs_list_dir(path: str = ".", recursive: bool = False, max_depth: int = 3) -> str:
    """List files and directories at the given path."""
    p = Path(path).expanduser().resolve()
    if not p.exists():
        return json.dumps({"error": f"Path does not exist: {p}"}, ensure_ascii=False)
    if not p.is_dir():
        return json.dumps({"error": f"Path is not a directory: {p}"}, ensure_ascii=False)

    entries = []
    if recursive:
        for root, dirs, files in os.walk(p):
            depth = len(Path(root).relative_to(p).parts)
            if depth > max_depth:
                dirs.clear()  # prune deeper dirs
                continue
            for f in files:
                fp = Path(root) / f
                rel = str(fp.relative_to(p))
                entries.append(_file_entry(fp, rel))
            for d in dirs:
                dp = Path(root) / d
                rel = str(dp.relative_to(p))
                entries.append({"name": rel, "type": "dir"})
    else:
        for child in sorted(p.iterdir()):
            rel = child.name
            if child.is_dir():
                entries.append({"name": rel, "type": "dir"})
            else:
                entries.append(_file_entry(child, rel))

    return json.dumps({"path": str(p), "entries": entries, "count": len(entries)}, ensure_ascii=False)


def fs_create_dir(path: str) -> str:
    """Create a directory (and parent directories if needed)."""
    p = Path(path).expanduser().resolve()
    try:
        p.mkdir(parents=True, exist_ok=True)
        return f"Directory created: {p}"
    except Exception as e:
        return f"Error creating directory: {e}"


def fs_change_dir(path: str) -> str:
    """Change current working directory."""
    p = Path(path).expanduser().resolve()
    if not p.exists():
        return f"Error: Path does not exist: {p}"
    if not p.is_dir():
        return f"Error: Path is not a directory: {p}"
    os.chdir(p)
    return f"Working directory changed to: {p}"


# ─── File read/write ───────────────────────────────────────────

def fs_read_file(path: str, encoding: str = "utf-8", max_lines: int = 200) -> str:
    """Read a text file (txt/json/csv etc.) with line numbers."""
    p = Path(path).expanduser().resolve()
    if not p.exists():
        return json.dumps({"error": f"File does not exist: {p}"}, ensure_ascii=False)
    if p.is_dir():
        return json.dumps({"error": f"Path is a directory, not a file: {p}"}, ensure_ascii=False)

    try:
        suffix = p.suffix.lower()

        if suffix == ".json":
            content = json.loads(p.read_text(encoding=encoding))
            return json.dumps({"path": str(p), "type": "json", "content": content}, ensure_ascii=False)

        if suffix == ".csv":
            with open(p, encoding=encoding, newline="") as f:
                reader = csv.DictReader(f)
                rows = list(reader)
            return json.dumps({"path": str(p), "type": "csv", "columns": reader.fieldnames, "rows": rows, "row_count": len(rows)}, ensure_ascii=False)

        # Default: text file with line numbers
        text = p.read_text(encoding=encoding)
        lines = text.splitlines()
        if len(lines) > max_lines:
            shown = lines[:max_lines]
            numbered = [f"{i:>6}\t{l}" for i, l in enumerate(shown, 1)]
            numbered.append(f"... (truncated, {len(lines)} total lines, showing first {max_lines})")
        else:
            numbered = [f"{i:>6}\t{l}" for i, l in enumerate(lines, 1)]

        return json.dumps({
            "path": str(p),
            "type": "text",
            "content": "\n".join(numbered),
            "line_count": len(lines),
        }, ensure_ascii=False)

    except Exception as e:
        return json.dumps({"error": f"Failed to read file: {e}"}, ensure_ascii=False)


def fs_write_file(path: str, content: str, encoding: str = "utf-8") -> str:
    """Write content to a file. Creates the file (and parent dirs) if needed."""
    p = Path(path).expanduser().resolve()
    try:
        p.parent.mkdir(parents=True, exist_ok=True)

        suffix = p.suffix.lower()
        if suffix == ".json":
            # If content looks like JSON dict/list, parse and pretty-write
            try:
                data = json.loads(content)
                p.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding=encoding)
                return f"JSON file written: {p} ({len(content)} chars input)"
            except json.JSONDecodeError:
                pass  # write as plain text

        p.write_text(content, encoding=encoding)
        return f"File written: {p} ({len(content)} chars)"
    except Exception as e:
        return f"Error writing file: {e}"


def fs_delete(path: str, recursive: bool = False) -> str:
    """Delete a file or directory."""
    p = Path(path).expanduser().resolve()
    if not p.exists():
        return f"Error: Path does not exist: {p}"

    try:
        if p.is_file():
            p.unlink()
            return f"File deleted: {p}"
        elif p.is_dir():
            if recursive:
                shutil.rmtree(p)
                return f"Directory deleted (recursive): {p}"
            else:
                if any(p.iterdir()):
                    return f"Error: Directory not empty. Use recursive=True to force delete."
                p.rmdir()
                return f"Empty directory deleted: {p}"
        return f"Error: Unknown path type: {p}"
    except Exception as e:
        return f"Error deleting: {e}"


def fs_rename(src: str, dst: str) -> str:
    """Rename or move a file/directory."""
    s = Path(src).expanduser().resolve()
    d = Path(dst).expanduser().resolve()
    if not s.exists():
        return f"Error: Source does not exist: {s}"

    try:
        d.parent.mkdir(parents=True, exist_ok=True)
        s.rename(d)
        return f"Renamed: {s} -> {d}"
    except Exception as e:
        return f"Error renaming: {e}"


def fs_copy(src: str, dst: str) -> str:
    """Copy a file or directory."""
    s = Path(src).expanduser().resolve()
    d = Path(dst).expanduser().resolve()
    if not s.exists():
        return f"Error: Source does not exist: {s}"

    try:
        d.parent.mkdir(parents=True, exist_ok=True)
        if s.is_file():
            shutil.copy2(s, d)
            return f"File copied: {s} -> {d}"
        elif s.is_dir():
            shutil.copytree(s, d, dirs_exist_ok=True)
            return f"Directory copied: {s} -> {d}"
        return f"Error: Unknown source type"
    except Exception as e:
        return f"Error copying: {e}"


# ─── File metadata ─────────────────────────────────────────────

def fs_file_info(path: str) -> str:
    """Get file metadata: size, suffix, modification time, type."""
    p = Path(path).expanduser().resolve()
    if not p.exists():
        return json.dumps({"error": f"Path does not exist: {p}"}, ensure_ascii=False)

    try:
        stat = p.stat()
        info = {
            "path": str(p),
            "name": p.name,
            "suffix": p.suffix,
            "stem": p.stem,
            "is_dir": p.is_dir(),
            "is_file": p.is_file(),
            "size_bytes": stat.st_size,
            "size_human": _human_size(stat.st_size),
            "modified": _format_time(stat.st_mtime),
            "created": _format_time(stat.st_ctime),
        }
        return json.dumps(info, ensure_ascii=False)
    except Exception as e:
        return json.dumps({"error": f"Failed to get file info: {e}"}, ensure_ascii=False)


# ─── Helpers ───────────────────────────────────────────────────

def _file_entry(fp: Path, rel: str) -> dict:
    """Build a file entry dict for listing."""
    try:
        s = fp.stat()
        return {
            "name": rel,
            "type": "file",
            "suffix": fp.suffix,
            "size": _human_size(s.st_size),
            "modified": _format_time(s.st_mtime),
        }
    except OSError:
        return {"name": rel, "type": "file", "suffix": fp.suffix}


def _human_size(size: int) -> str:
    """Format file size in human-readable form."""
    for unit in ("B", "KB", "MB", "GB", "TB"):
        if size < 1024:
            return f"{size:.1f} {unit}" if unit != "B" else f"{size} {unit}"
        size /= 1024
    return f"{size:.1f} PB"


def _format_time(timestamp: float) -> str:
    """Format a Unix timestamp to readable string."""
    from datetime import datetime
    return datetime.fromtimestamp(timestamp).strftime("%Y-%m-%d %H:%M:%S")


# ─── Factory ───────────────────────────────────────────────────

def create_fs_tools() -> list[LocalFunction]:
    """Create file system LocalFunction tools."""

    tools = []

    tools.append(LocalFunction(
        card=ToolCard(
            id="fs_list_dir",
            name="fs_list_dir",
            description="列出目录下的文件和文件夹。可指定是否递归遍历子目录。",
            input_params={
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "目录路径，默认当前目录", "default": "."},
                    "recursive": {"type": "boolean", "description": "是否递归遍历子目录", "default": False},
                    "max_depth": {"type": "integer", "description": "递归最大深度，默认 3", "default": 3},
                },
                "required": [],
            },
        ),
        func=fs_list_dir,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="fs_create_dir",
            name="fs_create_dir",
            description="创建文件夹。如父目录不存在会自动创建。",
            input_params={
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "要创建的文件夹路径"},
                },
                "required": ["path"],
            },
        ),
        func=fs_create_dir,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="fs_change_dir",
            name="fs_change_dir",
            description="切换当前工作目录。",
            input_params={
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "要切换到的目录路径"},
                },
                "required": ["path"],
            },
        ),
        func=fs_change_dir,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="fs_read_file",
            name="fs_read_file",
            description="读取文件内容。自动识别格式：txt 返回带行号的文本，json 返回解析后的对象，csv 返回行列数据。",
            input_params={
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "文件路径"},
                    "encoding": {"type": "string", "description": "文件编码，默认 utf-8", "default": "utf-8"},
                    "max_lines": {"type": "integer", "description": "最大显示行数，默认 200", "default": 200},
                },
                "required": ["path"],
            },
        ),
        func=fs_read_file,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="fs_write_file",
            name="fs_write_file",
            description="写入文件内容。自动创建父目录。如果路径以 .json 结尾且内容是 JSON，会格式化保存。可用于保存导航结果、数据分析结果等。",
            input_params={
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "文件路径"},
                    "content": {"type": "string", "description": "要写入的内容"},
                    "encoding": {"type": "string", "description": "文件编码，默认 utf-8", "default": "utf-8"},
                },
                "required": ["path", "content"],
            },
        ),
        func=fs_write_file,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="fs_delete",
            name="fs_delete",
            description="删除文件或文件夹。删除非空文件夹需设置 recursive=True。",
            input_params={
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "要删除的路径"},
                    "recursive": {"type": "boolean", "description": "是否递归删除非空文件夹", "default": False},
                },
                "required": ["path"],
            },
        ),
        func=fs_delete,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="fs_rename",
            name="fs_rename",
            description="重命名或移动文件/文件夹。",
            input_params={
                "type": "object",
                "properties": {
                    "src": {"type": "string", "description": "原路径"},
                    "dst": {"type": "string", "description": "新路径"},
                },
                "required": ["src", "dst"],
            },
        ),
        func=fs_rename,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="fs_copy",
            name="fs_copy",
            description="复制文件或文件夹。",
            input_params={
                "type": "object",
                "properties": {
                    "src": {"type": "string", "description": "源路径"},
                    "dst": {"type": "string", "description": "目标路径"},
                },
                "required": ["src", "dst"],
            },
        ),
        func=fs_copy,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="fs_file_info",
            name="fs_file_info",
            description="查看文件元数据：大小、后缀、修改时间、是否目录等。",
            input_params={
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "文件或目录路径"},
                },
                "required": ["path"],
            },
        ),
        func=fs_file_info,
    ))

    return tools