"""TP-IF-051: v2.2 参数取值补充（JSON / dict schema / callable / PyAny / path / container）。

用例源：openspec/tests/testcases/interface/pybind_surface_testcase.yaml
（TC_IF_PYBIND_SURFACE_051_001~030）。

判定口径：参数取值约定-v2.3 §0——正常/边界通过，异常直接失败；
不按契约优先、不按当前代码实现。原 8 条 known-defect 已修实现，
当前 30/30 通过。
"""
from __future__ import annotations

import json
from types import MappingProxyType
from typing import Any

import pytest

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"
CARD = '{"name":"n","description":"d","endpoint":"http://127.0.0.1:1"}'
CFG = '{"host":"127.0.0.1","port":0}'


def _tool(rust: Any):
    return rust.ToolCard("t", "t", "d")


def _server(rust: Any, **kwargs):
    return rust.A2aServer(CARD, CFG, **kwargs)


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_001", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_001(rust: Any) -> None:
    """JSON-BOM-A2aClient 配置。"""
    with pytest.raises(RuntimeError, match="parse config failed"):
        rust.A2aClient("﻿{}")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_002", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_002(rust: Any) -> None:
    """JSON-尾随垃圾-A2aClient 配置。"""
    with pytest.raises(RuntimeError, match="parse config failed"):
        rust.A2aClient("{}garbage")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_003", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_003(rust: Any) -> None:
    """JSON-数组-A2aClient 配置。"""
    with pytest.raises(RuntimeError, match="parse config failed"):
        rust.A2aClient("[]")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_004", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_004(rust: Any) -> None:
    """JSON-null-A2aClient 配置。"""
    with pytest.raises(RuntimeError, match="parse config failed"):
        rust.A2aClient("null")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_005", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_005(rust: Any) -> None:
    """JSON-数组-McpClient 配置。"""
    with pytest.raises(RuntimeError, match="parse config failed"):
        rust.McpClient("[]")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_006", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_006(rust: Any) -> None:
    """JSON-重复键-McpClient 配置。"""
    with pytest.raises(RuntimeError, match="duplicate field"):
        rust.McpClient('{"server_name":"a","server_name":"b","server_path":"p"}')


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_007", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_007(rust: Any) -> None:
    """JSON-BOM-A2aServer 卡片。"""
    with pytest.raises(RuntimeError, match="parse agent card json"):
        rust.A2aServer("﻿" + CARD, CFG, invoke_handler=lambda x: x)


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_008", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_008(rust: Any) -> None:
    """JSON-数组-A2aServer 卡片。"""
    with pytest.raises(RuntimeError, match="build card"):
        rust.A2aServer("[]", CFG, invoke_handler=lambda x: x)


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_009", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_009(rust: Any) -> None:
    """JSON-数组-A2aServer 配置。"""
    with pytest.raises(RuntimeError, match="parse config json"):
        rust.A2aServer(CARD, "[]", invoke_handler=lambda x: x)


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_010", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_010(rust: Any) -> None:
    """dict-非str键-ToolCard.input_params。"""
    with pytest.raises(TypeError, match="input_params"):
        rust.ToolCard("t", "t", "d", {1: "v"})


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_011", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_011(rust: Any) -> None:
    """dict-非str键-ModelClientConfig.custom_headers。"""
    with pytest.raises(TypeError, match="custom_headers"):
        rust.ModelClientConfig("p", "k", "u", False, {1: "v"})


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_012", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_012(rust: Any) -> None:
    """dict-嵌套值-ModelClientConfig.custom_headers。"""
    with pytest.raises(TypeError, match="custom_headers"):
        rust.ModelClientConfig("p", "k", "u", False, {"a": {"b": 1}})


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_013", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_013(rust: Any) -> None:
    """dict-非str键-OutputSchema.payload。"""
    with pytest.raises(TypeError, match="payload"):
        rust.OutputSchema("x", 0, {1: "v"})


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_014", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_014(rust: Any) -> None:
    """dict-非str键-CheckpointerConfig.conf。"""
    with pytest.raises(TypeError, match="conf"):
        rust.CheckpointerConfig(conf={1: "v"})


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_015", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_015(rust: Any) -> None:
    """callable-非callable-A2aServer.invoke_handler。"""
    with pytest.raises(TypeError, match="invoke_handler"):
        _server(rust, invoke_handler=123)


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_016", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_016(rust: Any) -> None:
    """callable-非callable-A2aServer.stream_handler。"""
    with pytest.raises(TypeError, match="stream_handler"):
        _server(rust, stream_handler="x")


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_017", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_017(rust: Any) -> None:
    """callable-非callable-CallbackTool.invoke。"""
    with pytest.raises(TypeError, match="callable"):
        rust.CallbackTool(_tool(rust), 123).invoke({})


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_018", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_018(rust: Any) -> None:
    """callable-签名不匹配-CallbackTool.invoke。"""
    with pytest.raises(TypeError, match="positional argument"):
        rust.CallbackTool(_tool(rust), lambda: 1).invoke({})


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_019", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_019(rust: Any) -> None:
    """callable-缺属性-ResourceMgr.add_tool。"""
    with pytest.raises(AttributeError, match="card"):
        rust.Runner.resource_mgr.add_tool(123)


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_020", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_020(rust: Any) -> None:
    """PyAny-mode-int-SysOperationCard。"""
    with pytest.raises(TypeError, match="mode must be OperationMode or str"):
        rust.SysOperationCard(mode=123)


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_021", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_021(rust: Any) -> None:
    """PyAny-mode-list-SysOperationCard。"""
    with pytest.raises(TypeError, match="mode must be OperationMode or str"):
        rust.SysOperationCard(mode=[])


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_022", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_022(rust: Any) -> None:
    """PyAny-work_config-dict-SysOperationCard。"""
    with pytest.raises(TypeError, match="LocalWorkConfig"):
        rust.SysOperationCard(work_config={})


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_023", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_023(rust: Any) -> None:
    """path-work_dir-int-LocalWorkConfig。"""
    with pytest.raises(TypeError, match="work_dir"):
        rust.LocalWorkConfig(123)


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_024", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_024(rust: Any) -> None:
    """container-Mapping-ToolCard.input_params。"""
    with pytest.raises(TypeError, match="input_params"):
        rust.ToolCard("t", "t", "d", MappingProxyType({}))


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_025", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_025(rust: Any) -> None:
    """dict-嵌套值-ToolCard.input_params。"""
    card = rust.ToolCard("t", "t", "d", {"a": {"b": 1}})
    assert card.input_params == '{"a":{"b":1}}'


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_026", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_026(rust: Any) -> None:
    """dict-嵌套值-CheckpointerConfig.conf。"""
    cfg = rust.CheckpointerConfig(conf={"a": {"b": 1}})
    assert cfg.conf == {"a": {"b": 1}}


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_027", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_027(rust: Any) -> None:
    """PyAny-mode-typo-SysOperationCard。"""
    assert rust.SysOperationCard(mode="sanbox").mode == rust.OperationMode.LOCAL


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_028", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_028(rust: Any) -> None:
    """dict-3键-ToolCard.input_params。"""
    card = rust.ToolCard("t", "t", "d", {"a": 1, "b": 2, "c": 3})
    assert json.loads(card.input_params) == {"a": 1, "b": 2, "c": 3}


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_029", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_029(rust: Any) -> None:
    """container-tuple-configure_prompt_template。"""
    cfg = rust.ReActAgentConfig().configure_prompt_template(({},))
    assert cfg.max_iterations == 5


@pytest.mark.tc(tc_id="TC_IF_PYBIND_SURFACE_051_030", testpoint_ref="TP-IF-051", design_id=DESIGN_ID)
def test_tc_if_pybind_surface_051_030(rust: Any) -> None:
    """JSON-未知字段-A2aClient 配置。"""
    client = rust.A2aClient(json.dumps({"endpoint": "http://127.0.0.1:1", "x": 1}))
    assert client.endpoint == "http://127.0.0.1:1"
