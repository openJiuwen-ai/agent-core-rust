"""日志配置快照与双 backend（default / loguru）FFI 回归测试。"""

from __future__ import annotations

import logging

import pytest

from openjiuwen_py.common import (
    LogManager,
    configure_log_config,
    get_log_config_snapshot,
    llm_logger,
)
from openjiuwen_py.common.logging.log_config import (
    configure_log_config as sub_configure,
    get_log_config_snapshot as sub_snapshot,
)


def _make_config(backend: str, directory, console: str = "stdout") -> dict:
    cfg: dict = {
        "backend": backend,
        "level": "INFO",
        "loggers": {"common": {"level": "DEBUG"}, "strict": {"level": "ERROR"}},
    }
    if backend == "default":
        cfg.update(log_path=str(directory), output=["console", "file"])
    else:
        cfg.update(
            defaults={"level": "INFO"},
            sinks={
                "terminal": {"target": console, "level": "ERROR", "format": "{message}", "enqueue": False},
                "detail": {"target": str(directory / "detail.log"), "level": "DEBUG", "format": "{message}", "enqueue": False},
                "errors": {"target": str(directory / "errors.log"), "level": "ERROR", "format": "{message}", "enqueue": False},
            },
            routes={"*": ["terminal", "detail", "errors"]},
        )
    return cfg


def _all_logs(directory) -> str:
    return "\n".join(p.read_text(encoding="utf-8") for p in directory.rglob("*.log"))


@pytest.mark.parametrize("backend", ["default", "loguru"])
def test_log_config_snapshot_and_independent_levels(backend, tmp_path, capsys):
    assert sub_configure is configure_log_config
    assert sub_snapshot is get_log_config_snapshot

    configure_log_config(_make_config(backend, tmp_path / "logs"))
    snap = get_log_config_snapshot()
    snap["level"] = 999  # 原地修改快照不得污染全局状态
    assert get_log_config_snapshot()["level"] == logging.INFO

    common = LogManager.get_logger("common")
    strict = LogManager.get_logger("strict")
    assert LogManager.get_logger("common") is common

    common.debug("dbg-visible")
    strict.warning("strict-hidden")
    strict.error("strict-visible")
    llm_logger.info("llm-visible")

    files = _all_logs(tmp_path / "logs")
    assert "dbg-visible" in files
    assert "strict-hidden" not in files
    assert "strict-visible" in files
    assert "llm-visible" in files

    # LogManager.reset() 后惰性 llm_logger 与未来模块按最新快照重建
    updated = get_log_config_snapshot()
    updated["level"] = logging.ERROR
    for entry in updated["loggers"].values():
        entry["level"] = logging.ERROR
    if backend == "loguru":
        updated["defaults"]["level"] = logging.ERROR
        for sink in updated["sinks"].values():
            sink["level"] = logging.ERROR
    configure_log_config(updated)
    capsys.readouterr()

    llm_logger.warning("after-reset-hidden")
    llm_logger.error("after-reset-error")
    LogManager.get_logger("future-mod").warning("future-hidden")

    captured = capsys.readouterr()
    console = captured.out + captured.err
    assert "after-reset-hidden" not in console
    assert "future-hidden" not in console
    assert console.count("after-reset-error") == 1


@pytest.mark.parametrize("backend", ["default", "loguru"])
def test_file_only_routes_never_leak_to_console(backend, tmp_path, capsys):
    cfg = _make_config(backend, tmp_path / "fileonly")
    if backend == "default":
        cfg["output"] = ["file"]
    else:
        cfg["routes"] = {"*": ["detail", "errors"]}
    configure_log_config(cfg)
    capsys.readouterr()

    LogManager.get_logger("common").debug("only-in-file")
    captured = capsys.readouterr()
    assert "only-in-file" not in captured.out + captured.err
    assert "only-in-file" in _all_logs(tmp_path / "fileonly")


def test_logger_handler_filter_and_reconfigure_methods(tmp_path):
    configure_log_config(_make_config("default", tmp_path / "ops"))
    logger = LogManager.get_logger("ops")
    records: list[str] = []

    class CaptureHandler(logging.Handler):
        def emit(self, record):
            records.append(record.getMessage())

    class DropFilter(logging.Filter):
        def filter(self, record):
            return "drop" not in record.getMessage()

    h = CaptureHandler()
    f = DropFilter()
    logger.add_handler(h)
    logger.add_filter(f)
    logger.info("keep-me")
    logger.info("drop-me")
    assert records == ["keep-me"]

    logger.remove_filter(f)
    logger.info("drop-now-kept")
    assert records == ["keep-me", "drop-now-kept"]

    logger.remove_handler(h)
    logger.info("after-remove")
    assert records == ["keep-me", "drop-now-kept"]
    assert isinstance(logger.get_config(), dict)
    logger.reconfigure(_make_config("default", tmp_path / "ops2"))


def test_file_only_after_reset_with_initialized_rust_logger(tmp_path, capfd):
    previous = get_log_config_snapshot()
    LogManager.initialize()
    old = LogManager.get_logger("existing")
    try:
        configure_log_config({"output": ["file"], "log_path": str(tmp_path), "level": "INFO"})
        old.warning("existing-file-only")
        LogManager.get_logger("new").warning("new-file-only")
        captured = capfd.readouterr()
        assert "file-only" not in captured.out + captured.err
        content = _all_logs(tmp_path)
        assert content.count("existing-file-only") == content.count("new-file-only") == 1
    finally:
        configure_log_config(previous)
