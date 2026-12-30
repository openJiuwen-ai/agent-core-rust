"""日志（llm_logger / LogManager / Logger）与 ModelContext 门面。"""

from __future__ import annotations

import asyncio

import pytest

from openjiuwen_py.common import LogManager, Logger, RustLogManager, RustLogger, llm_logger
from openjiuwen_py.context import ContextEngine, ModelContext, RustModelContext
from openjiuwen_py.model import AssistantMessage, ToolMessage, UserMessage


@pytest.fixture(autouse=True)
def _rust_log_backend():
    """库导入不再自动安装 Rust 日志后端（默认静默），这里显式开启。"""
    RustLogManager.initialize()
    yield


# ---------------------------------------------------------------- Logger


def test_logger_is_python_wrapper_over_rust_logger():
    logger = LogManager.get_logger("logging-test")
    assert isinstance(logger, Logger)
    assert isinstance(logger._inner, RustLogger)
    assert logger.target.endswith("logging-test")


def test_logger_supports_printf_args_and_exc_info(capfd):
    logger = LogManager.get_logger("logging-test-args")
    logger.info("hello %s and %d", "world", 42)
    logger.warning("with exc", exc_info=ValueError("boom"))
    captured = capfd.readouterr()
    text = captured.out + captured.err
    assert "hello world and 42" in text
    assert "ValueError: boom" in text


def test_logger_exception_attaches_traceback(capfd):
    logger = LogManager.get_logger("logging-test-exc")
    try:
        raise KeyError("k")
    except KeyError:
        logger.exception("failed %s", "step")
    captured = capfd.readouterr()
    text = captured.out + captured.err
    assert "failed step" in text
    assert "KeyError" in text


def test_logger_log_accepts_numeric_level():
    logger = LogManager.get_logger("logging-test-level")
    logger.log(30, "warning-marker")
    logger.set_level("INFO")
    assert logger.get_config() is not None


def test_logger_tolerates_bad_format_args(capfd):
    logger = LogManager.get_logger("logging-test-badfmt")
    logger.info("value %d", "not-a-number")
    captured = capfd.readouterr()
    text = captured.out + captured.err
    assert "value %d" in text


# ---------------------------------------------------------------- LogManager


def test_get_logger_caches_by_name_with_is_semantics():
    first = LogManager.get_logger("logging-test-cache")
    second = LogManager.get_logger("logging-test-cache")
    assert first is second
    assert LogManager.get_logger("logging-test-other") is not first


def test_reset_clears_the_cache():
    first = LogManager.get_logger("logging-test-reset")
    LogManager.reset()
    assert LogManager.get_logger("logging-test-reset") is not first


def test_initialize_and_set_max_level_are_delegated():
    LogManager.initialize()
    LogManager.set_max_level("INFO")
    assert isinstance(RustLogManager, type)


def test_llm_logger_is_lazy_and_survives_reset(capfd):
    llm_logger.info("llm-before")
    LogManager.reset()
    llm_logger.warning("llm-after")
    captured = capfd.readouterr()
    text = captured.out + captured.err
    assert "llm-before" in text
    assert "llm-after" in text


def test_llm_logger_delegates_attributes():
    assert llm_logger.target.endswith("llm")


# ---------------------------------------------------------------- ModelContext


@pytest.fixture
def context() -> ModelContext:
    engine = ContextEngine()
    return engine.create_context("logging-test-ctx", "logging-test-session")


def test_context_engine_returns_python_wrapper(context):
    assert isinstance(context, ModelContext)
    assert isinstance(context._inner, RustModelContext)
    assert context.session_id == "logging-test-session"
    assert context.context_id == "logging-test-ctx"


def test_get_context_returns_the_same_live_context():
    """`get_context` 每次返回新的 pyclass 实例，但共享底层 context 状态。"""
    engine = ContextEngine()
    created = engine.create_context("c", "s")
    fetched = engine.get_context("c", "s")
    created.add_messages_sync(UserMessage(content="shared"))
    assert [m.content for m in fetched.get_messages_sync()] == ["shared"]


@pytest.mark.asyncio
async def test_add_messages_accepts_single_message(context):
    added = await context.add_messages(UserMessage(content="hi"))
    assert [type(item).__name__ for item in added] == ["UserMessage"]
    messages = await context.get_messages()
    assert [(type(m).__name__, m.content) for m in messages] == [("UserMessage", "hi")]


@pytest.mark.asyncio
async def test_add_messages_accepts_list_and_dict(context):
    await context.add_messages([UserMessage(content="a"), {"role": "assistant", "content": "b"}])
    messages = await context.get_messages()
    assert [type(m).__name__ for m in messages] == ["UserMessage", "AssistantMessage"]


@pytest.mark.asyncio
async def test_get_messages_returns_message_objects(context):
    await context.add_messages(
        [
            UserMessage(content="u"),
            AssistantMessage(content="a"),
            ToolMessage(content="t", tool_call_id="tc1"),
        ]
    )
    messages = await context.get_messages()
    assert [type(m).__name__ for m in messages] == ["UserMessage", "AssistantMessage", "ToolMessage"]
    assert messages[2].tool_call_id == "tc1"


@pytest.mark.asyncio
async def test_sync_entries_still_work(context):
    context.add_messages_sync(UserMessage(content="sync"))
    assert len(context) == 1
    assert [m.content for m in context.get_messages_sync()] == ["sync"]
    context.set_messages_sync([UserMessage(content="replaced")])
    assert [m.content for m in context.get_messages_sync()] == ["replaced"]
    context.clear_messages_sync()
    assert len(context) == 0


@pytest.mark.asyncio
async def test_async_add_messages_does_not_block_loop(context):
    ticks = 0

    async def ticker():
        nonlocal ticks
        while True:
            await asyncio.sleep(0.001)
            ticks += 1

    task = asyncio.create_task(ticker())
    try:
        for index in range(20):
            await context.add_messages(UserMessage(content=f"m{index}"))
    finally:
        task.cancel()
    assert ticks > 0


def test_unknown_role_stays_dict(context):
    context.add_messages_sync({"role": "custom", "content": "x"})
    messages = context.get_messages_sync()
    assert isinstance(messages[0], dict)
    assert messages[0]["role"] == "custom"
