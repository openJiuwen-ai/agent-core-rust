"""FFI 层日志配置快照与后端路由管理。

支持 `backend="default"` 与 `backend="loguru"` 两种配置结构，底层完全基于 Python
标准库 `logging`（零新增生产依赖），独立命名空间且 `propagate=False`，不污染宿主
`root` logger 或普通 `openjiuwen` stdlib logger。
"""

from __future__ import annotations

import copy
import json
import logging
import os
import sys
import threading
from pathlib import Path
from typing import Any

__all__ = [
    "configure_log",
    "configure_log_config",
    "get_log_config_snapshot",
    "normalize_level",
]

_LEVEL_MAP: dict[str, int] = {
    "NOTSET": logging.NOTSET,
    "TRACE": 5,
    "DEBUG": logging.DEBUG,
    "INFO": logging.INFO,
    "WARNING": logging.WARNING,
    "WARN": logging.WARNING,
    "ERROR": logging.ERROR,
    "CRITICAL": logging.CRITICAL,
    "FATAL": logging.CRITICAL,
}

_LEVEL_NAMES_RUST: tuple[tuple[int, str], ...] = (
    (logging.CRITICAL, "error"),
    (logging.ERROR, "error"),
    (logging.WARNING, "warn"),
    (logging.INFO, "info"),
    (logging.DEBUG, "debug"),
)


def normalize_level(level: Any, default: int = logging.INFO) -> int:
    """将级别名称或整型值规范化为标准整型级别。"""
    if level is None:
        return default
    if isinstance(level, bool):
        return default
    if isinstance(level, int):
        return level
    if isinstance(level, str):
        text = level.strip().upper()
        if text.isdigit():
            return int(text)
        if text in _LEVEL_MAP:
            return _LEVEL_MAP[text]
    return default


def level_to_rust_name(level: int) -> str:
    if level <= 5:
        return "trace"
    for threshold, name in _LEVEL_NAMES_RUST:
        if level >= threshold:
            return name
    return "debug"


def _default_config() -> dict[str, Any]:
    return {
        "backend": "default",
        "level": logging.INFO,
        "output": ["console"],
        "log_path": "",
        "loggers": {},
    }


def _normalize_config(raw: dict[str, Any]) -> dict[str, Any]:
    if not isinstance(raw, dict):
        raise ValueError("logging_config must be a dict")
    cfg = copy.deepcopy(raw)
    backend = str(cfg.get("backend") or "default").strip().lower()
    if backend not in {"default", "loguru"}:
        raise ValueError(f"Unsupported logging backend: {backend!r}")
    cfg["backend"] = backend
    base_level = normalize_level(cfg.get("level"), logging.INFO)
    cfg["level"] = base_level

    loggers = cfg.get("loggers")
    if not isinstance(loggers, dict):
        loggers = {}
    normalized_loggers: dict[str, dict[str, Any]] = {}
    for name, entry in loggers.items():
        item = copy.deepcopy(entry) if isinstance(entry, dict) else {}
        if "level" in item:
            item["level"] = normalize_level(item["level"], base_level)
        normalized_loggers[str(name)] = item
    cfg["loggers"] = normalized_loggers

    if backend == "default":
        output = cfg.get("output")
        if output is None:
            cfg["output"] = ["console"]
        elif isinstance(output, str):
            cfg["output"] = [output]
        else:
            cfg["output"] = [str(o) for o in output]
        cfg.setdefault("log_path", "")
    else:
        defaults = cfg.get("defaults")
        defaults = copy.deepcopy(defaults) if isinstance(defaults, dict) else {}
        defaults["level"] = normalize_level(defaults.get("level"), base_level)
        cfg["defaults"] = defaults

        sinks = cfg.get("sinks")
        sinks = copy.deepcopy(sinks) if isinstance(sinks, dict) else {}
        for sink_name, sink_cfg in sinks.items():
            if isinstance(sink_cfg, dict) and "level" in sink_cfg:
                sink_cfg["level"] = normalize_level(sink_cfg["level"], defaults["level"])
        cfg["sinks"] = sinks

        routes = cfg.get("routes")
        cfg["routes"] = copy.deepcopy(routes) if isinstance(routes, dict) else {}

    return cfg


_LOCK = threading.RLock()
_LOG_CONFIG: dict[str, Any] = _default_config()
_ON_RECONFIGURE_HOOKS: list[Any] = []


def _register_reconfigure_hook(hook: Any) -> None:
    with _LOCK:
        if hook not in _ON_RECONFIGURE_HOOKS:
            _ON_RECONFIGURE_HOOKS.append(hook)


def get_log_config_snapshot() -> dict[str, Any]:
    """返回当前规范化日志配置的深拷贝，防止调用方原地污染。"""
    with _LOCK:
        return copy.deepcopy(_LOG_CONFIG)


def configure_log_config(logging_config: dict[str, Any]) -> None:
    """校验并规范化新配置，替换全局快照并通知 `LogManager` 重建 logger。"""
    normalized = _normalize_config(logging_config)
    with _LOCK:
        global _LOG_CONFIG
        _LOG_CONFIG = normalized
        hooks = list(_ON_RECONFIGURE_HOOKS)
    for hook in hooks:
        hook(copy.deepcopy(normalized))


def configure_log(config_path: str | os.PathLike[str]) -> None:
    """从 JSON / YAML 文件加载日志配置并应用。"""
    path = Path(config_path)
    text = path.read_text(encoding="utf-8")
    if path.suffix.lower() in {".yaml", ".yml"}:
        try:
            import yaml  # type: ignore[import-untyped]
        except ImportError as exc:
            raise RuntimeError("PyYAML is required to load YAML log config") from exc
        data = yaml.safe_load(text) or {}
    else:
        data = json.loads(text)
    if isinstance(data, dict) and "logging" in data and isinstance(data["logging"], dict):
        data = data["logging"]
    configure_log_config(data)


class _DynamicStreamHandler(logging.Handler):
    """每次 emit 时动态读取当前 `sys.stdout` / `sys.stderr`，兼容 pytest capsys。"""

    def __init__(self, stream_name: str = "stdout") -> None:
        super().__init__()
        self._stream_name = "stderr" if "stderr" in stream_name.lower() else "stdout"

    def emit(self, record: logging.LogRecord) -> None:
        try:
            msg = self.format(record)
            stream = getattr(sys, self._stream_name, sys.stderr)
            stream.write(msg + "\n")
            stream.flush()
        except Exception:
            self.handleError(record)


def _effective_stdlib_level(level: int) -> int:
    # stdlib Logger 的 level=0 (NOTSET) 会向上继承 root 级别，用 1 保证所有标准级别均放行且不继承 root。
    return level if level != logging.NOTSET else 1


def _build_handlers_for_logger(
    log_type: str,
    config: dict[str, Any],
) -> tuple[int, list[logging.Handler]]:
    """根据当前配置快照，为给定 `log_type` 计算有效级别与 handler 列表。"""
    backend = config.get("backend", "default")
    base_level = normalize_level(config.get("level"), logging.INFO)
    logger_override = (config.get("loggers") or {}).get(log_type) or {}

    handlers: list[logging.Handler] = []
    if backend == "default":
        effective_level = normalize_level(logger_override.get("level"), base_level)
        outputs = logger_override.get("output", config.get("output", ["console"]))
        if isinstance(outputs, str):
            outputs = [outputs]
        fmt = logging.Formatter("%(asctime)s | %(levelname)s | %(name)s | %(message)s")

        if "console" in outputs:
            h = _DynamicStreamHandler("stdout")
            h.setLevel(_effective_stdlib_level(effective_level))
            h.setFormatter(fmt)
            handlers.append(h)

        log_path = str(config.get("log_path") or "").strip()
        if "file" in outputs and log_path:
            directory = Path(log_path)
            directory.mkdir(parents=True, exist_ok=True)
            safe_name = "".join(ch if (ch.isalnum() or ch in "._-") else "_" for ch in log_type) or "common"
            fh = logging.FileHandler(directory / f"{safe_name}.log", encoding="utf-8")
            fh.setLevel(_effective_stdlib_level(effective_level))
            fh.setFormatter(fmt)
            handlers.append(fh)
        return effective_level, handlers

    # backend == "loguru"
    defaults = config.get("defaults") or {}
    default_level = normalize_level(defaults.get("level"), base_level)
    effective_level = normalize_level(logger_override.get("level"), default_level)
    sinks = config.get("sinks") or {}
    routes = config.get("routes") or {}
    route_sinks = routes.get(log_type)
    if route_sinks is None:
        route_sinks = routes.get("*", [])

    for sink_name in route_sinks:
        sink_cfg = sinks.get(sink_name)
        if not isinstance(sink_cfg, dict):
            continue
        target = str(sink_cfg.get("target") or "").strip()
        if not target:
            continue
        sink_level = normalize_level(sink_cfg.get("level"), effective_level)
        fmt_str = str(sink_cfg.get("format") or "{message}")
        py_fmt = fmt_str.replace("{message}", "%(message)s").replace("{level}", "%(levelname)s")
        formatter = logging.Formatter(py_fmt)
        lowered = target.lower()
        if lowered in {"stdout", "sys.stdout", "stderr", "sys.stderr"}:
            h: logging.Handler = _DynamicStreamHandler(lowered)
        else:
            file_path = Path(target)
            file_path.parent.mkdir(parents=True, exist_ok=True)
            h = logging.FileHandler(file_path, encoding="utf-8")
        h.setLevel(_effective_stdlib_level(sink_level))
        h.setFormatter(formatter)
        handlers.append(h)

    return effective_level, handlers
