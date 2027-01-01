"""Python/PyO3 绑定面 B2 批次：TP-IF-005 ~ TP-IF-008（IF 005~008，共 74 条）。

覆盖 BaseCard / AgentCard / ToolCard+ToolInfo / ModelClientConfig 四组接口用例，
每条用例对应一个 ``test_<tc_id 小写>`` 函数，并通过 ``@pytest.mark.tc``
保留 tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``rust`` 夹具与 ``harness.py`` 的 ``loads``；
本文件不修改 conftest/harness/pytest.ini，也不引入三方依赖。
"""

from __future__ import annotations

import re
from typing import Any

import pytest

from harness import loads

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"

# uuid4 大写/小写均可，标准 36 位 8-4-4-4-12 带连字符格式。
UUID4_PATTERN = re.compile(
    r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-4[0-9a-fA-F]{3}-"
    r"[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}"
)


# ---------------------------------------------------------------------------
# TP-IF-005 BaseCard（IF-PYBIND-005）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_001",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_001(rust: Any) -> None:
    """PYBIND-005 正常：BaseCard 默认 name/description 为空串，id 非空。"""
    card = rust.BaseCard()
    assert card.name == ""
    assert card.description == ""
    assert card.id != ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_002",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_002(rust: Any) -> None:
    """PYBIND-005 正常：name/description 可写且回读一致。"""
    card = rust.BaseCard()
    card.name = "n"
    card.description = "d"
    assert card.name == "n"
    assert card.description == "d"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_003",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_003(rust: Any) -> None:
    """PYBIND-005 正常：to_str 以 id= 开头且含 ,name= 片段。"""
    card = rust.BaseCard()
    text = card.to_str()
    assert text.startswith("id=")
    assert ",name=" in text


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_009",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_009(rust: Any) -> None:
    """PYBIND-005 正常：BaseCard.name 默认空串。"""
    assert rust.BaseCard().name == ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_010",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_010(rust: Any) -> None:
    """PYBIND-005 正常：BaseCard.description 默认空串。"""
    assert rust.BaseCard().description == ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_011",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_011(rust: Any) -> None:
    """PYBIND-005 正常：BaseCard.id 返回非空 str。"""
    card_id = rust.BaseCard().id
    assert isinstance(card_id, str)
    assert card_id != ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_012",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_012(rust: Any) -> None:
    """PYBIND-005 正常：name setter 写入后回读 abc。"""
    card = rust.BaseCard()
    card.name = "abc"
    assert card.name == "abc"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_013",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_013(rust: Any) -> None:
    """PYBIND-005 正常：description setter 写入后回读 desc。"""
    card = rust.BaseCard()
    card.description = "desc"
    assert card.description == "desc"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_014",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_014(rust: Any) -> None:
    """PYBIND-005 正常：to_str 含 id 值。"""
    card = rust.BaseCard(name="demo")
    assert card.id in card.to_str()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_015",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_015(rust: Any) -> None:
    """PYBIND-005 正常：to_str 含 name 值。"""
    card = rust.BaseCard(name="demo")
    assert card.name in card.to_str()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_016",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_016(rust: Any) -> None:
    """PYBIND-005 正常：仅传 name 时 description 默认空串。"""
    card = rust.BaseCard(name="n")
    assert card.description == ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_017",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_017(rust: Any) -> None:
    """PYBIND-005 正常：仅传 description 时 name 默认空串。"""
    card = rust.BaseCard(description="d")
    assert card.name == ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_004",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_004(rust: Any) -> None:
    """PYBIND-005 异常：name=None 抛 TypeError（拒绝 None 当空串）。"""
    with pytest.raises(TypeError, match="name"):
        rust.BaseCard(name=None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_005",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_005(rust: Any) -> None:
    """PYBIND-005 异常：description=int 抛 TypeError（拒绝静默转换）。"""
    with pytest.raises(TypeError, match="description"):
        rust.BaseCard(description=123)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_006",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_006(rust: Any) -> None:
    """PYBIND-005 异常：id 只读，赋值抛 AttributeError。"""
    card = rust.BaseCard()
    with pytest.raises(AttributeError, match="id"):
        card.id = "x"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_018",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_018(rust: Any) -> None:
    """PYBIND-005 异常：name=bytes 抛 TypeError。"""
    with pytest.raises(TypeError, match="name"):
        rust.BaseCard(name=b"x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_019",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_019(rust: Any) -> None:
    """PYBIND-005 异常：description=list 抛 TypeError。"""
    with pytest.raises(TypeError, match="description"):
        rust.BaseCard(description=[])


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_007",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_007(rust: Any) -> None:
    """PYBIND-005 边界：name 接受 256 字符。"""
    card = rust.BaseCard(name="a" * 256)
    assert card.name == "a" * 256


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_008",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_005_008(rust: Any) -> None:
    """PYBIND-005 边界：id 为 36 位带连字符 uuid4（D-03 known-gap）。"""
    card_id = rust.BaseCard().id
    assert UUID4_PATTERN.fullmatch(card_id) is not None, card_id


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_005_020",
    testpoint_ref="TP-IF-005",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_005_020(rust: Any) -> None:
    """PYBIND-005 边界：name 接受空串。"""
    assert rust.BaseCard(name="").name == ""


# ---------------------------------------------------------------------------
# TP-IF-006 AgentCard（IF-PYBIND-006）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_001",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_001(rust: Any) -> None:
    """PYBIND-006 正常：仅传必填 id，id 回读。"""
    assert rust.AgentCard("agent-1").id == "agent-1"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_002",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_002(rust: Any) -> None:
    """PYBIND-006 正常：id/name/description 三字段可读。"""
    card = rust.AgentCard("a", "n", "d")
    assert card.id == "a"
    assert card.name == "n"
    assert card.description == "d"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_006",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_006(rust: Any) -> None:
    """PYBIND-006 正常：AgentCard.id 回读传入值。"""
    assert rust.AgentCard("a").id == "a"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_007",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_007(rust: Any) -> None:
    """PYBIND-006 正常：AgentCard.name 默认空串。"""
    assert rust.AgentCard("a").name == ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_008",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_008(rust: Any) -> None:
    """PYBIND-006 正常：AgentCard.description 默认空串。"""
    assert rust.AgentCard("a").description == ""


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_009",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_009(rust: Any) -> None:
    """PYBIND-006 正常：传入 description 后回读。"""
    assert rust.AgentCard("a", description="d").description == "d"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_010",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_010(rust: Any) -> None:
    """PYBIND-006 正常：三字段构造后回读且类型正确。"""
    card = rust.AgentCard("a", "n", "d")
    assert isinstance(card, rust.AgentCard)
    assert (card.id, card.name, card.description) == ("a", "n", "d")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_011",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_011(rust: Any) -> None:
    """PYBIND-006 正常：位置参数构造可用。"""
    card = rust.AgentCard("a", "n", "d")
    assert isinstance(card, rust.AgentCard)
    assert (card.id, card.name, card.description) == ("a", "n", "d")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_003",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_003(rust: Any) -> None:
    """PYBIND-006 异常：缺必填 id 抛 TypeError。"""
    with pytest.raises(TypeError, match="id"):
        rust.AgentCard()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_004",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_004(rust: Any) -> None:
    """PYBIND-006 异常：name 只读，写入抛 AttributeError。"""
    card = rust.AgentCard("a")
    with pytest.raises(AttributeError, match="name"):
        card.name = "x"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_012",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_012(rust: Any) -> None:
    """PYBIND-006 异常：id=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="id"):
        rust.AgentCard(123)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_013",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_013(rust: Any) -> None:
    """PYBIND-006 异常：description 只读，写入抛 AttributeError。"""
    card = rust.AgentCard("a")
    with pytest.raises(AttributeError, match="description"):
        card.description = "x"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_005",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_005(rust: Any) -> None:
    """PYBIND-006 异常：空串 id 应抛 ValueError。"""
    with pytest.raises(ValueError, match="id"):
        rust.AgentCard("")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_006_014",
    testpoint_ref="TP-IF-006",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_006_014(rust: Any) -> None:
    """PYBIND-006 边界：id 接受 256 字符。"""
    card = rust.AgentCard("a" * 256)
    assert isinstance(card, rust.AgentCard)
    assert card.id == "a" * 256


# ---------------------------------------------------------------------------
# TP-IF-007 ToolCard / ToolInfo（IF-PYBIND-007）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_001",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_001(rust: Any) -> None:
    """PYBIND-007 正常：input_params=dict 序列化为 JSON 串。"""
    card = rust.ToolCard("t", "n", "d", {"a": 1})
    assert isinstance(card.input_params, str)
    assert loads(card.input_params) == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_002",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_002(rust: Any) -> None:
    """PYBIND-007 正常：省略 input_params 时回退 ``{}``。"""
    assert rust.ToolCard("t", "n", "d").input_params == "{}"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_003",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_003(rust: Any) -> None:
    """PYBIND-007 正常：3 键入参 JSON 等价、键不丢失。"""
    params = {"a": 1, "b": 2, "c": 3}
    card = rust.ToolCard("t", "n", "d", params)
    assert loads(card.input_params) == params


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_006",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_006(rust: Any) -> None:
    """PYBIND-007 正常：tool_info().parameters 为 JSON 串。"""
    info = rust.ToolCard("t", "n", "d", {"a": 1}).tool_info()
    assert isinstance(info.parameters, str)
    assert loads(info.parameters) == {"a": 1}


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_007",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_007(rust: Any) -> None:
    """PYBIND-007 正常：to_openai_tool 的 type 为 function。"""
    info = rust.ToolCard("t", "n", "d").tool_info()
    payload = loads(info.to_openai_tool())
    assert payload["type"] == "function"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_008",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_008(rust: Any) -> None:
    """PYBIND-007 正常：ToolCard.id 回读。"""
    assert rust.ToolCard("t", "n", "d").id == "t"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_009",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_009(rust: Any) -> None:
    """PYBIND-007 正常：ToolCard.name 回读。"""
    assert rust.ToolCard("t", "n", "d").name == "n"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_010",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_010(rust: Any) -> None:
    """PYBIND-007 正常：ToolCard.description 回读。"""
    assert rust.ToolCard("t", "n", "d").description == "d"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_011",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_011(rust: Any) -> None:
    """PYBIND-007 正常：位置参数构造返回 ToolCard 实例。"""
    card = rust.ToolCard("t", "n", "d")
    assert isinstance(card, rust.ToolCard)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_012",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_012(rust: Any) -> None:
    """PYBIND-007 正常：空 dict 入参序列化为 ``{}``。"""
    assert rust.ToolCard("t", "n", "d", {}).input_params == "{}"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_013",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_013(rust: Any) -> None:
    """PYBIND-007 正常：tool_info().name 与卡片 name 一致。"""
    assert rust.ToolCard("t", "n", "d").tool_info().name == "n"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_014",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_014(rust: Any) -> None:
    """PYBIND-007 正常：tool_info().parameters 与构造入参一致。"""
    params = {"a": 1}
    info = rust.ToolCard("t", "n", "d", params).tool_info()
    assert loads(info.parameters) == params


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_004",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_004(rust: Any) -> None:
    """PYBIND-007 异常：input_params=list 抛 TypeError。"""
    with pytest.raises(TypeError, match="input_params"):
        rust.ToolCard("t", "n", "d", [1])


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_005",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_005(rust: Any) -> None:
    """PYBIND-007 异常：input_params=str 抛 TypeError。"""
    with pytest.raises(TypeError, match="input_params"):
        rust.ToolCard("t", "n", "d", "x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_015",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_015(rust: Any) -> None:
    """PYBIND-007 异常：缺必填 id 抛 TypeError。"""
    with pytest.raises(TypeError, match="id"):
        rust.ToolCard()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_016",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_016(rust: Any) -> None:
    """PYBIND-007 异常：缺必填 description 抛 TypeError。"""
    with pytest.raises(TypeError, match="description"):
        rust.ToolCard("t", "n")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_019",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_019(rust: Any) -> None:
    """PYBIND-007 异常：id=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="id"):
        rust.ToolCard(1, "n", "d")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_017",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_017(rust: Any) -> None:
    """PYBIND-007 边界：省略与显式 None 均回退 ``{}``。"""
    assert rust.ToolCard("t", "n", "d").input_params == "{}"
    assert rust.ToolCard("t", "n", "d", None).input_params == "{}"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_018",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_018(rust: Any) -> None:
    """PYBIND-007 边界：256 键入参被接受且键数不丢。"""
    params = {f"k{index}": index for index in range(256)}
    card = rust.ToolCard("t", "n", "d", params)
    assert isinstance(card, rust.ToolCard)
    assert len(loads(card.input_params)) == 256


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_007_020",
    testpoint_ref="TP-IF-007",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_007_020(rust: Any) -> None:
    """PYBIND-007 边界：to_openai_tool 为 function 且 function.name 与卡片一致。"""
    card = rust.ToolCard("t", "n", "d")
    payload = loads(card.tool_info().to_openai_tool())
    assert payload["type"] == "function"
    assert payload["function"]["name"] == card.name


# ---------------------------------------------------------------------------
# TP-IF-008 ModelClientConfig（IF-PYBIND-008）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_001",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_001(rust: Any) -> None:
    """PYBIND-008 正常：3 个必填字段构造后 getter 回读。"""
    config = rust.ModelClientConfig("openai", "k", "http://x")
    assert config.client_provider == "openai"
    assert config.api_key == "k"
    assert config.api_base == "http://x"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_002",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_002(rust: Any) -> None:
    """PYBIND-008 正常：不传 verify_ssl 时默认 False。"""
    config = rust.ModelClientConfig("openai", "k", "http://x")
    assert config.verify_ssl is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_003",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_003(rust: Any) -> None:
    """PYBIND-008 正常：custom_headers=dict 被接受。"""
    config = rust.ModelClientConfig("openai", "k", "http://x", custom_headers={"X": "1"})
    assert isinstance(config, rust.ModelClientConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_008",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_008(rust: Any) -> None:
    """PYBIND-008 正常：client_provider getter 回读。"""
    config = rust.ModelClientConfig("openai", "k", "http://x")
    assert config.client_provider == "openai"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_009",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_009(rust: Any) -> None:
    """PYBIND-008 正常：api_key getter 回读。"""
    config = rust.ModelClientConfig("openai", "k", "http://x")
    assert config.api_key == "k"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_010",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_010(rust: Any) -> None:
    """PYBIND-008 正常：api_base getter 回读。"""
    config = rust.ModelClientConfig("openai", "k", "http://x")
    assert config.api_base == "http://x"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_011",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_011(rust: Any) -> None:
    """PYBIND-008 正常：verify_ssl getter 返回 bool。"""
    config = rust.ModelClientConfig("openai", "k", "http://x")
    assert isinstance(config.verify_ssl, bool)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_012",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_012(rust: Any) -> None:
    """PYBIND-008 正常：不传 custom_headers 可正常构造。"""
    config = rust.ModelClientConfig("openai", "k", "http://x")
    assert isinstance(config, rust.ModelClientConfig)
    assert config.api_key == "k"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_013",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_013(rust: Any) -> None:
    """PYBIND-008 正常：custom_headers={} 被接受。"""
    config = rust.ModelClientConfig("openai", "k", "http://x", custom_headers={})
    assert isinstance(config, rust.ModelClientConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_014",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_014(rust: Any) -> None:
    """PYBIND-008 正常：位置参数构造可用且字段回读。"""
    config = rust.ModelClientConfig("p", "k", "b")
    assert isinstance(config, rust.ModelClientConfig)
    assert (config.client_provider, config.api_key, config.api_base) == ("p", "k", "b")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_015",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_015(rust: Any) -> None:
    """PYBIND-008 正常：显式 verify_ssl=True 回读为 True。"""
    config = rust.ModelClientConfig("p", "k", "b", True)
    assert config.verify_ssl is True


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_016",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_016(rust: Any) -> None:
    """PYBIND-008 正常：多头部 dict 被接受。"""
    config = rust.ModelClientConfig(
        "p", "k", "b", custom_headers={"A": "1", "B": "2"}
    )
    assert isinstance(config, rust.ModelClientConfig)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_004",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_004(rust: Any) -> None:
    """PYBIND-008 异常：custom_headers=list 抛 TypeError。"""
    with pytest.raises(TypeError, match="custom_headers"):
        rust.ModelClientConfig("p", "k", "b", False, [1])


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_005",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_005(rust: Any) -> None:
    """PYBIND-008 异常：必填缺失抛 TypeError（缺 api_key）。"""
    with pytest.raises(TypeError, match="api_key"):
        rust.ModelClientConfig("p", api_base="b")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_006",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_006(rust: Any) -> None:
    """PYBIND-008 异常：api_key=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="api_key"):
        rust.ModelClientConfig("p", 1, "b")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_017",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_017(rust: Any) -> None:
    """PYBIND-008 异常：client_provider=None 抛 TypeError。"""
    with pytest.raises(TypeError, match="client_provider"):
        rust.ModelClientConfig(None, "k", "b")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_018",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_018(rust: Any) -> None:
    """PYBIND-008 异常：api_base=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="api_base"):
        rust.ModelClientConfig("p", "k", 1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_020",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_020(rust: Any) -> None:
    """PYBIND-008 异常：verify_ssl='false' 抛 TypeError。"""
    with pytest.raises(TypeError, match="verify_ssl"):
        rust.ModelClientConfig("p", "k", "b", "false")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_007",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
def test_tc_if_pybind_surface_008_007(rust: Any) -> None:
    """PYBIND-008 边界：verify_ssl 默认 False，与 Java 面不同（D-24 known-gap）。"""
    config = rust.ModelClientConfig("p", "k", "b")
    assert config.verify_ssl is False


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_008_019",
    testpoint_ref="TP-IF-008",
    design_id=DESIGN_ID,
)
def test_tc_if_pybind_surface_008_019(rust: Any) -> None:
    """PYBIND-008 边界：空 api_key 被接受。"""
    config = rust.ModelClientConfig("p", "", "b")
    assert isinstance(config, rust.ModelClientConfig)
    assert config.api_key == ""
