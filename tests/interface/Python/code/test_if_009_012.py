"""Python/PyO3 绑定面 B3 批次：TP-IF-009 ~ TP-IF-012（IF 009~012，共 84 条）。

覆盖 ModelRequestConfig / UserMessage、AssistantMessage / OutputSchema /
SysOperationCard、LocalWorkConfig 四组接口用例，每条用例对应一个
``test_<tc_id 小写>`` 函数，并通过 ``@pytest.mark.tc`` 保留
tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``rust`` 夹具；本文件不修改
conftest/harness/pytest.ini，也不引入三方依赖。

说明：PyO3 枚举属性每次读取返回等值对象而非同一对象，因此
OperationMode 的枚举语义按 ``==`` 断言。
"""

from __future__ import annotations

import json
from typing import Any

import pytest

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"


# ---------------------------------------------------------------------------
# TP-IF-009 ModelRequestConfig（IF-PYBIND-009）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_001",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_001(rust: Any) -> None:
    """PYBIND-009 正常：构造缺省 temperature=0.7、top_p=0.1。"""
    config = rust.ModelRequestConfig("m")
    assert config.temperature == 0.7
    assert config.top_p == 0.1


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_002",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_002(rust: Any) -> None:
    """PYBIND-009 正常：不传 max_tokens 时构造成功（缺省 None）。"""
    config = rust.ModelRequestConfig("m")
    # ModelRequestConfig 未暴露 max_tokens getter，缺省路径以构造成功及默认值验证。
    assert isinstance(config, rust.ModelRequestConfig)
    assert config.temperature == 0.7
    assert config.top_p == 0.1


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_009",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_009(rust: Any) -> None:
    """PYBIND-009 正常：model getter 回读构造入参。"""
    assert rust.ModelRequestConfig("m").model == "m"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_010",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_010(rust: Any) -> None:
    """PYBIND-009 正常：temperature getter 返回默认值 0.7。"""
    assert rust.ModelRequestConfig("m").temperature == 0.7


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_011",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_011(rust: Any) -> None:
    """PYBIND-009 正常：top_p getter 返回默认值 0.1。"""
    assert rust.ModelRequestConfig("m").top_p == 0.1


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_012",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_012(rust: Any) -> None:
    """PYBIND-009 正常：显式 max_tokens=100 被接受。"""
    config = rust.ModelRequestConfig("m", max_tokens=100)
    assert isinstance(config, rust.ModelRequestConfig)
    assert config.model == "m"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_013",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_013(rust: Any) -> None:
    """PYBIND-009 正常：显式 temperature=0.5 被接受并回读。"""
    config = rust.ModelRequestConfig("m", temperature=0.5)
    assert isinstance(config, rust.ModelRequestConfig)
    assert config.temperature == 0.5


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_014",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_014(rust: Any) -> None:
    """PYBIND-009 正常：显式 top_p=0.9 被接受并回读。"""
    config = rust.ModelRequestConfig("m", top_p=0.9)
    assert isinstance(config, rust.ModelRequestConfig)
    assert config.top_p == 0.9


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_015",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_015(rust: Any) -> None:
    """PYBIND-009 正常：位置参数 (model, temperature, top_p) 生效。"""
    config = rust.ModelRequestConfig("m", 0.2, 0.3)
    assert isinstance(config, rust.ModelRequestConfig)
    assert config.model == "m"
    assert config.temperature == 0.2
    assert config.top_p == 0.3


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_016",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_016(rust: Any) -> None:
    """PYBIND-009 正常：显式 max_tokens=1000000 被接受。"""
    config = rust.ModelRequestConfig("m", max_tokens=1000000)
    assert isinstance(config, rust.ModelRequestConfig)
    assert config.model == "m"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_017",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_017(rust: Any) -> None:
    """PYBIND-009 正常：显式 temperature=0 被接受并回读。"""
    config = rust.ModelRequestConfig("m", temperature=0)
    assert isinstance(config, rust.ModelRequestConfig)
    assert config.temperature == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_018",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_018(rust: Any) -> None:
    """PYBIND-009 正常：显式 top_p=0 被接受并回读。"""
    config = rust.ModelRequestConfig("m", top_p=0)
    assert isinstance(config, rust.ModelRequestConfig)
    assert config.top_p == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_005",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_005(rust: Any) -> None:
    """PYBIND-009 异常：max_tokens=-1 抛 OverflowError。"""
    with pytest.raises(OverflowError, match="can't convert negative int to unsigned"):
        rust.ModelRequestConfig("m", max_tokens=-1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_006",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_006(rust: Any) -> None:
    """PYBIND-009 异常：max_tokens='10' 抛 TypeError。"""
    with pytest.raises(TypeError, match="max_tokens"):
        rust.ModelRequestConfig("m", max_tokens="10")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_007",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_007(rust: Any) -> None:
    """PYBIND-009 异常：max_tokens=1.5 抛 TypeError。"""
    with pytest.raises(TypeError, match="max_tokens"):
        rust.ModelRequestConfig("m", max_tokens=1.5)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_019",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_019(rust: Any) -> None:
    """PYBIND-009 异常：缺少必填 model 抛 TypeError。"""
    with pytest.raises(TypeError, match="model"):
        rust.ModelRequestConfig()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_003",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_003(rust: Any) -> None:
    """PYBIND-009 边界：max_tokens=0 被接受。"""
    config = rust.ModelRequestConfig("m", max_tokens=0)
    assert isinstance(config, rust.ModelRequestConfig)
    assert config.model == "m"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_004",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_004(rust: Any) -> None:
    """PYBIND-009 边界：max_tokens 取 u32 上界 4294967295 被接受。"""
    config = rust.ModelRequestConfig("m", max_tokens=2**32 - 1)
    assert isinstance(config, rust.ModelRequestConfig)
    assert config.model == "m"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_008",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_009_008(rust: Any) -> None:
    """PYBIND-009 边界：temperature 默认 0.7，与 core 0.95 不同（D-02 known-gap）。"""
    assert rust.ModelRequestConfig("m").temperature == 0.7


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_009_020",
    testpoint_ref="TP-IF-009",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_009_020(rust: Any) -> None:
    """PYBIND-009 边界：temperature=-1.5 无范围校验被接受。"""
    config = rust.ModelRequestConfig("m", temperature=-1.5)
    assert isinstance(config, rust.ModelRequestConfig)
    assert config.temperature == -1.5


# ---------------------------------------------------------------------------
# TP-IF-010 UserMessage / AssistantMessage（IF-PYBIND-010）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_001",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_001(rust: Any) -> None:
    """PYBIND-010 正常：UserMessage 默认 content 为空串、role=user。"""
    message = rust.UserMessage()
    assert message.content == ""
    assert message.role == "user"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_002",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_002(rust: Any) -> None:
    """PYBIND-010 正常：UserMessage.content setter 写入可回读。"""
    message = rust.UserMessage()
    message.content = "hello"
    assert message.content == "hello"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_003",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_003(rust: Any) -> None:
    """PYBIND-010 正常：AssistantMessage 默认 role=assistant。"""
    assert rust.AssistantMessage().role == "assistant"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_006",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_006(rust: Any) -> None:
    """PYBIND-010 正常：UserMessage.content 回读构造入参。"""
    assert rust.UserMessage("hello").content == "hello"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_007",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_007(rust: Any) -> None:
    """PYBIND-010 正常：AssistantMessage.content 回读构造入参。"""
    assert rust.AssistantMessage("hi").content == "hi"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_008",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_008(rust: Any) -> None:
    """PYBIND-010 正常：UserMessage.role getter 返回 user。"""
    assert rust.UserMessage().role == "user"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_009",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_009(rust: Any) -> None:
    """PYBIND-010 正常：AssistantMessage.content setter 写入可回读。"""
    message = rust.AssistantMessage()
    message.content = "x"
    assert message.content == "x"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_010",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_010(rust: Any) -> None:
    """PYBIND-010 正常：UserMessage 中文 content 回读一致。"""
    assert rust.UserMessage("你好").content == "你好"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_004",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_004(rust: Any) -> None:
    """PYBIND-010 异常：UserMessage content=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="content"):
        rust.UserMessage(content=123)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_005",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_005(rust: Any) -> None:
    """PYBIND-010 异常：UserMessage.role 只读。"""
    message = rust.UserMessage()
    with pytest.raises(AttributeError, match="role"):
        message.role = "x"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_011",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_011(rust: Any) -> None:
    """PYBIND-010 异常：UserMessage content=None 抛 TypeError。"""
    with pytest.raises(TypeError, match="content"):
        rust.UserMessage(content=None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_012",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_012(rust: Any) -> None:
    """PYBIND-010 异常：UserMessage content=list 抛 TypeError。"""
    with pytest.raises(TypeError, match="content"):
        rust.UserMessage(content=[])


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_013",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_013(rust: Any) -> None:
    """PYBIND-010 边界：UserMessage 接受空串 content。"""
    assert rust.UserMessage("").content == ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_010_014",
    testpoint_ref="TP-IF-010",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_010_014(rust: Any) -> None:
    """PYBIND-010 边界：UserMessage 接受 256 字符 content。"""
    assert rust.UserMessage("a" * 256).content == "a" * 256


# ---------------------------------------------------------------------------
# TP-IF-011 OutputSchema（IF-PYBIND-011）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_001",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_001(rust: Any) -> None:
    """PYBIND-011 正常：构造后 type/index/payload 三属性可回读。"""
    schema = rust.OutputSchema("answer", 0, {"output": "x"})
    assert schema.type == "answer"
    assert schema.index == 0
    assert schema.payload == {"output": "x"}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_002",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_002(rust: Any) -> None:
    """PYBIND-011 正常：llm_output 静态构造返回固定形状。"""
    schema = rust.OutputSchema.llm_output("c")
    assert schema.type == "llm_output"
    assert schema.index == 0
    assert isinstance(schema.payload, dict)
    assert schema.payload["content"] == "c"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_003",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_003(rust: Any) -> None:
    """PYBIND-011 正常：answer 静态构造返回固定形状。"""
    schema = rust.OutputSchema.answer("o")
    assert schema.type == "answer"
    assert schema.index == 0
    assert isinstance(schema.payload, dict)
    assert schema.payload["output"] == "o"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_004",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_004(rust: Any) -> None:
    """PYBIND-011 正常：error 静态构造返回固定形状。"""
    schema = rust.OutputSchema.error("e")
    assert schema.type == "error"
    assert schema.index == 0
    assert isinstance(schema.payload, dict)
    assert schema.payload["output"] == "e"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_005",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_005(rust: Any) -> None:
    """PYBIND-011 正常：tool_call 静态构造返回固定形状。"""
    schema = rust.OutputSchema.tool_call("t", {"a": 1})
    assert schema.type == "tool_call"
    assert schema.index == 0
    assert isinstance(schema.payload, dict)
    assert schema.payload["tool_name"] == "t"
    assert schema.payload["tool_args"] == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_006",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_006(rust: Any) -> None:
    """PYBIND-011 正常：tool_result 静态构造返回固定形状。"""
    # 契约要求 tool_result 为 str，用例中的 dict 结果以 JSON 字符串传入。
    tool_result = json.dumps({"r": 1})
    schema = rust.OutputSchema.tool_result("t", tool_result, {"a": 1})
    assert schema.type == "tool_result"
    assert schema.index == 0
    assert isinstance(schema.payload, dict)
    assert schema.payload["tool_result"] == tool_result


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_009",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_009(rust: Any) -> None:
    """PYBIND-011 正常：type getter 回读构造入参。"""
    schema = rust.OutputSchema("answer", 0, {"output": "x"})
    assert schema.type == "answer"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_010",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_010(rust: Any) -> None:
    """PYBIND-011 正常：index getter 回读构造入参。"""
    schema = rust.OutputSchema("answer", 3, {"output": "x"})
    assert schema.index == 3


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_011",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_011(rust: Any) -> None:
    """PYBIND-011 正常：payload getter 返回 dict。"""
    schema = rust.OutputSchema("answer", 0, {"output": "x"})
    assert isinstance(schema.payload, dict)
    assert schema.payload == {"output": "x"}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_012",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_012(rust: Any) -> None:
    """PYBIND-011 正常：llm_output 的 payload.result_type 为 answer。"""
    schema = rust.OutputSchema.llm_output("c")
    assert schema.payload["result_type"] == "answer"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_013",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_013(rust: Any) -> None:
    """PYBIND-011 正常：answer 构造的 index 为 0。"""
    assert rust.OutputSchema.answer("o").index == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_014",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_014(rust: Any) -> None:
    """PYBIND-011 正常：error 构造的 payload.output 回读。"""
    assert rust.OutputSchema.error("e").payload["output"] == "e"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_015",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_015(rust: Any) -> None:
    """PYBIND-011 正常：tool_call 构造的 payload.tool_name 回读。"""
    assert rust.OutputSchema.tool_call("t", {}).payload["tool_name"] == "t"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_016",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_016(rust: Any) -> None:
    """PYBIND-011 正常：tool_result 构造的 payload.tool_result 回读。"""
    # 契约要求 tool_result 为 str，用例中的 dict 结果以 JSON 字符串传入。
    tool_result = json.dumps({"r": 1})
    schema = rust.OutputSchema.tool_result("t", tool_result, {})
    assert schema.payload["tool_result"] == tool_result


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_017",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_017(rust: Any) -> None:
    """PYBIND-011 正常：tool_result 构造的 payload.tool_args 为 dict。"""
    schema = rust.OutputSchema.tool_result("t", "", {"a": 1})
    assert schema.payload["tool_args"] == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_007",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_007(rust: Any) -> None:
    """PYBIND-011 异常：payload=list 抛 TypeError。"""
    with pytest.raises(TypeError, match="payload"):
        rust.OutputSchema("answer", 0, [1])


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_008",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_008(rust: Any) -> None:
    """PYBIND-011 异常：index=-1 抛 OverflowError。"""
    with pytest.raises(OverflowError, match="can't convert negative int to unsigned"):
        rust.OutputSchema("answer", -1, {})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_018",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_018(rust: Any) -> None:
    """PYBIND-011 异常：type_=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="type_"):
        rust.OutputSchema(1, 0, {})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_019",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_019(rust: Any) -> None:
    """PYBIND-011 异常：index='0' 抛 TypeError。"""
    with pytest.raises(TypeError, match="index"):
        rust.OutputSchema("a", "0", {})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_023",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_023(rust: Any) -> None:
    """PYBIND-011 异常：tool_call 的 tool_args=list 抛 TypeError。"""
    with pytest.raises(TypeError, match="tool_args"):
        rust.OutputSchema.tool_call("t", [])


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_024",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_024(rust: Any) -> None:
    """PYBIND-011 异常：缺少必填 payload 抛 TypeError。"""
    with pytest.raises(TypeError, match="payload"):
        rust.OutputSchema("a", 0)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_020",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_020(rust: Any) -> None:
    """PYBIND-011 边界：index=0 被接受。"""
    assert rust.OutputSchema("a", 0, {}).index == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_021",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_021(rust: Any) -> None:
    """PYBIND-011 边界：payload={} 被接受。"""
    schema = rust.OutputSchema("a", 0, {})
    assert isinstance(schema, rust.OutputSchema)
    assert schema.payload == {}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_022",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_022(rust: Any) -> None:
    """PYBIND-011 边界：payload 接受嵌套 dict。"""
    schema = rust.OutputSchema("a", 0, {"x": {"y": 1}})
    assert schema.payload == {"x": {"y": 1}}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_011_025",
    testpoint_ref="TP-IF-011",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_011_025(rust: Any) -> None:
    """PYBIND-011 边界：index 取 u32 上界被接受。"""
    schema = rust.OutputSchema("a", 2**32 - 1, {})
    assert schema.index == 2**32 - 1


# ---------------------------------------------------------------------------
# TP-IF-012 SysOperationCard / LocalWorkConfig（IF-PYBIND-012）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_001",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_001(rust: Any) -> None:
    """PYBIND-012 正常：SysOperationCard 默认 mode=LOCAL。"""
    assert rust.SysOperationCard().mode == rust.OperationMode.LOCAL


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_002",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_002(rust: Any) -> None:
    """PYBIND-012 正常：mode='sandbox' 归一为 SANDBOX。"""
    assert rust.SysOperationCard(mode="sandbox").mode == rust.OperationMode.SANDBOX


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_003",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_003(rust: Any) -> None:
    """PYBIND-012 正常：mode='SANDBOX' 大小写不敏感归一为 SANDBOX。"""
    assert rust.SysOperationCard(mode="SANDBOX").mode == rust.OperationMode.SANDBOX


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_004",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_004(rust: Any) -> None:
    """PYBIND-012 正常：未知字符串 mode 回落为 LOCAL。"""
    assert rust.SysOperationCard(mode="other").mode == rust.OperationMode.LOCAL


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_007",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_007(rust: Any) -> None:
    """PYBIND-012 正常：LocalWorkConfig.work_dir getter 回读。"""
    assert rust.LocalWorkConfig(work_dir="/tmp").work_dir == "/tmp"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_009",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_009(rust: Any) -> None:
    """PYBIND-012 正常：显式 OperationMode.SANDBOX 被接受。"""
    card = rust.SysOperationCard(mode=rust.OperationMode.SANDBOX)
    assert isinstance(card, rust.SysOperationCard)
    assert card.mode == rust.OperationMode.SANDBOX


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_010",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_010(rust: Any) -> None:
    """PYBIND-012 正常：mode=None 回落为 LOCAL。"""
    card = rust.SysOperationCard(mode=None)
    assert isinstance(card, rust.SysOperationCard)
    assert card.mode == rust.OperationMode.LOCAL


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_011",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_011(rust: Any) -> None:
    """PYBIND-012 正常：work_config=None 被接受。"""
    card = rust.SysOperationCard(work_config=None)
    assert isinstance(card, rust.SysOperationCard)
    assert card.mode == rust.OperationMode.LOCAL


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_012",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_012(rust: Any) -> None:
    """PYBIND-012 正常：SysOperationCard.id 为非空字符串。"""
    card_id = rust.SysOperationCard().id
    assert isinstance(card_id, str)
    assert card_id != ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_013",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_013(rust: Any) -> None:
    """PYBIND-012 正常：LocalWorkConfig 默认 work_dir 为 None。"""
    assert rust.LocalWorkConfig().work_dir is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_014",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_014(rust: Any) -> None:
    """PYBIND-012 正常：LocalWorkConfig 显式 None 时 work_dir 为 None。"""
    assert rust.LocalWorkConfig(None).work_dir is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_015",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_015(rust: Any) -> None:
    """PYBIND-012 正常：work_config 传入 LocalWorkConfig 实例被接受。"""
    card = rust.SysOperationCard(work_config=rust.LocalWorkConfig("/tmp"))
    assert isinstance(card, rust.SysOperationCard)
    assert card.mode == rust.OperationMode.LOCAL


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_016",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_016(rust: Any) -> None:
    """PYBIND-012 正常：mode='local' 归一为 LOCAL。"""
    assert rust.SysOperationCard(mode="local").mode == rust.OperationMode.LOCAL


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_017",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_017(rust: Any) -> None:
    """PYBIND-012 正常：mode='Sandbox' 归一为 SANDBOX。"""
    assert rust.SysOperationCard(mode="Sandbox").mode == rust.OperationMode.SANDBOX


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_018",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_018(rust: Any) -> None:
    """PYBIND-012 正常：两张 SysOperationCard 的 id 不同。"""
    first_id = rust.SysOperationCard().id
    second_id = rust.SysOperationCard().id
    assert first_id != second_id


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_005",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_005(rust: Any) -> None:
    """PYBIND-012 异常：mode=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="mode must be OperationMode or str"):
        rust.SysOperationCard(mode=1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_006",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_006(rust: Any) -> None:
    """PYBIND-012 异常：work_config=dict 抛 TypeError。"""
    # PyO3 转换异常文案为 “cannot be converted to 'LocalWorkConfig'”。
    with pytest.raises(TypeError, match="LocalWorkConfig"):
        rust.SysOperationCard(work_config={"a": 1})


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_019",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_019(rust: Any) -> None:
    """PYBIND-012 异常：work_config=str 抛 TypeError。"""
    # PyO3 转换异常文案为 “cannot be converted to 'LocalWorkConfig'”。
    with pytest.raises(TypeError, match="LocalWorkConfig"):
        rust.SysOperationCard(work_config="/tmp")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_020",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_020(rust: Any) -> None:
    """PYBIND-012 异常：mode=1.5 抛 TypeError。"""
    with pytest.raises(TypeError, match="mode must be"):
        rust.SysOperationCard(mode=1.5)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_021",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_021(rust: Any) -> None:
    """PYBIND-012 异常：work_config=list 抛 TypeError。"""
    # PyO3 转换异常文案为 “cannot be converted to 'LocalWorkConfig'”。
    with pytest.raises(TypeError, match="LocalWorkConfig"):
        rust.SysOperationCard(work_config=[])


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_025",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_025(rust: Any) -> None:
    """PYBIND-012 异常：LocalWorkConfig work_dir=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="work_dir"):
        rust.LocalWorkConfig(123)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_008",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_008(rust: Any) -> None:
    """PYBIND-012 边界：SysOperationCard.id 为 36 位带连字符 uuid4。"""
    card_id = rust.SysOperationCard().id
    assert len(card_id) == 36
    assert card_id.count("-") == 4


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_022",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_022(rust: Any) -> None:
    """PYBIND-012 边界：LocalWorkConfig 接受空串 work_dir。"""
    assert rust.LocalWorkConfig("").work_dir == ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_023",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_023(rust: Any) -> None:
    """PYBIND-012 边界：mode='' 回落为 LOCAL。"""
    card = rust.SysOperationCard(mode="")
    assert isinstance(card, rust.SysOperationCard)
    assert card.mode == rust.OperationMode.LOCAL


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_012_024",
    testpoint_ref="TP-IF-012",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_012_024(rust: Any) -> None:
    """PYBIND-012 边界：LocalWorkConfig 接受 256 字符 work_dir。"""
    assert rust.LocalWorkConfig("a" * 256).work_dir == "a" * 256
