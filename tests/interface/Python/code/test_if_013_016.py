"""Python/PyO3 绑定面 B4 批次：TP-IF-013 ~ TP-IF-016（IF 013~016，共 78 条）。

覆盖 read_file / execute_code / execute_cmd / 结果对象四组接口用例，
每条用例对应一个 ``test_<tc_id 小写>`` 函数，并通过 ``@pytest.mark.tc``
保留 tc_id / testpoint_ref / design_id 三锚点。

复用根目录 ``conftest.py`` 的 ``rust`` / ``tmp_workdir`` 夹具与 ``harness.py`` 的
结果断言；本文件不修改 conftest/harness/pytest.ini，也不引入三方依赖。
"""

from __future__ import annotations

import os
from pathlib import Path
from typing import Any

import pytest

from harness import assert_op_error, assert_op_ok

DESIGN_ID = "TSD_IF_PYBIND_SURFACE_20261123"

SYS_OPERATION_ERROR = 199000


# ---------------------------------------------------------------------------
# 本批局部夹具：注册 SysOperationCard 并取回 SysOperation 句柄
# ---------------------------------------------------------------------------


@pytest.fixture()
def sysop(rust: Any, tmp_workdir: Path) -> Any:
    """注册 work_dir=tmp_workdir 的本地 SysOperation，返回 SysOperation 句柄。"""
    card = rust.SysOperationCard(
        mode=rust.OperationMode.LOCAL,
        work_config=rust.LocalWorkConfig(work_dir=str(tmp_workdir)),
    )
    registered = rust.Runner.resource_mgr.add_sys_operation(card)
    assert registered == f"registered_sysop_{card.id}"
    operation = rust.Runner.resource_mgr.get_sys_operation(card.id)
    assert operation is not None
    return operation


def _prepare_file(tmp_workdir: Path, relative: str, content: str) -> Path:
    """在 tmp_workdir 下按相对路径（可含子目录）写入文件并返回绝对路径。"""
    target = tmp_workdir / relative
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(content, encoding="utf-8")
    return target


# ---------------------------------------------------------------------------
# TP-IF-013 read_file（IF-PYBIND-013）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_001",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_001(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-013 正常：按绝对路径读取文件成功且 content 正确。"""
    target = _prepare_file(tmp_workdir, "tmp/hello.txt", "你好, jiuwen")
    result = await sysop.fs().read_file(str(target))
    assert_op_ok(result)
    assert result.data.content == "你好, jiuwen"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_002",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_002(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-013 正常：相对路径按卡片 work_dir 解析。"""
    _prepare_file(tmp_workdir, "rel.txt", "rel")
    result = await sysop.fs().read_file("rel.txt")
    assert_op_ok(result)
    assert result.data.content == "rel"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_003",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_003(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-013 正常：ReadFileResult.data 的 path/content/mode 字段齐全。"""
    _prepare_file(tmp_workdir, "tmp/f", "file-body")
    result = await sysop.fs().read_file("tmp/f")
    assert_op_ok(result)
    assert isinstance(result.data, rust.ReadFileData)
    assert isinstance(result.data.path, str)
    assert isinstance(result.data.content, str)
    assert result.data.mode == "text"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_004",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_004(rust: Any, sysop: Any) -> None:
    """PYBIND-013 边界：空路径返回 code==199000 且 data 为 None。"""
    result = await sysop.fs().read_file("")
    assert_op_error(result, SYS_OPERATION_ERROR)
    assert "path cannot be empty" in result.message


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_005",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_005(rust: Any, sysop: Any) -> None:
    """PYBIND-013 边界：文件不存在返回失败结果而非抛异常。"""
    result = await sysop.fs().read_file("no/such")
    assert_op_error(result, SYS_OPERATION_ERROR)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_006",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_006(rust: Any, sysop: Any) -> None:
    """PYBIND-013 异常：read_file 仅接受 path，额外 kwargs 抛 TypeError。"""
    with pytest.raises(TypeError, match="encoding"):
        await sysop.fs().read_file("p", encoding="utf-8")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_007",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_007(rust: Any, sysop: Any) -> None:
    """PYBIND-013 异常：path=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="path"):
        await sysop.fs().read_file(123)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_008",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_008(rust: Any, sysop: Any) -> None:
    """PYBIND-013 异常：path=None 抛 TypeError。"""
    with pytest.raises(TypeError, match="path"):
        await sysop.fs().read_file(None)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_009",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_013_009(rust: Any, tmp_workdir: Path) -> None:
    """PYBIND-013 边界：SysOperation.mode 恒为 LOCAL（D-15 known-gap）。

    即便卡片以 SANDBOX 注册，get_sys_operation 返回的 mode 仍为 LOCAL。
    """
    card = rust.SysOperationCard(
        mode=rust.OperationMode.SANDBOX,
        work_config=rust.LocalWorkConfig(work_dir=str(tmp_workdir)),
    )
    rust.Runner.resource_mgr.add_sys_operation(card)
    operation = rust.Runner.resource_mgr.get_sys_operation(card.id)
    assert operation is not None
    assert operation.mode == rust.OperationMode.LOCAL


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_010",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_010(rust: Any, sysop: Any) -> None:
    """PYBIND-013 异常：path=bytes 抛 TypeError。"""
    with pytest.raises(TypeError, match="path"):
        await sysop.fs().read_file(b"x")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_011",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_011(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-013 正常：read_file 返回 ReadFileResult 且 code==0。"""
    _prepare_file(tmp_workdir, "tmp/f", "file-body")
    result = await sysop.fs().read_file("tmp/f")
    assert isinstance(result, rust.ReadFileResult)
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_012",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_012(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-013 正常：成功时 message==success 且 code==0。"""
    _prepare_file(tmp_workdir, "tmp/f", "file-body")
    result = await sysop.fs().read_file("tmp/f")
    assert result.code == 0
    assert result.message == "success"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_013",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_013(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-013 正常：data.path 等于请求的绝对路径。"""
    target = _prepare_file(tmp_workdir, "tmp/f", "file-body")
    result = await sysop.fs().read_file(str(target))
    assert_op_ok(result)
    assert os.path.normcase(result.data.path) == os.path.normcase(str(target))


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_014",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_014(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-013 正常：data.mode 为 text。"""
    _prepare_file(tmp_workdir, "tmp/f", "file-body")
    result = await sysop.fs().read_file("tmp/f")
    assert_op_ok(result)
    assert result.data.mode == "text"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_015",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_015(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-013 正常：unicode 文件名可读取。"""
    _prepare_file(tmp_workdir, "tmp/中文.txt", "中文内容")
    result = await sysop.fs().read_file("tmp/中文.txt")
    assert_op_ok(result)
    assert result.data.content == "中文内容"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_016",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_016(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-013 正常：嵌套相对路径 a/b.txt 可读取。"""
    _prepare_file(tmp_workdir, "a/b.txt", "nested")
    result = await sysop.fs().read_file("a/b.txt")
    assert_op_ok(result)
    assert result.data.content == "nested"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_017",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_017(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-013 正常：返回 content 与文件内容一致。"""
    _prepare_file(tmp_workdir, "tmp/f", "content-check")
    result = await sysop.fs().read_file("tmp/f")
    assert_op_ok(result)
    assert result.data.content == "content-check"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_018",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_018(rust: Any, sysop: Any) -> None:
    """PYBIND-013 异常：缺少必填 path 抛 TypeError。"""
    with pytest.raises(TypeError, match="path"):
        await sysop.fs().read_file()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_019",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_019(rust: Any, sysop: Any) -> None:
    """PYBIND-013 边界：256 字符不存在路径返回合法结果对象（0 或 199000）。"""
    result = await sysop.fs().read_file("a" * 256)
    assert isinstance(result, rust.ReadFileResult)
    assert result.code in (0, SYS_OPERATION_ERROR)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_013_020",
    testpoint_ref="TP-IF-013",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_013_020(rust: Any, sysop: Any) -> None:
    """PYBIND-013 边界：unicode 路径返回合法结果对象（0 或 199000）。"""
    result = await sysop.fs().read_file("中文")
    assert isinstance(result, rust.ReadFileResult)
    assert result.code in (0, SYS_OPERATION_ERROR)


# ---------------------------------------------------------------------------
# TP-IF-014 execute_code（IF-PYBIND-014）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_001",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_001(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：python 代码执行成功且 stdout 含输出。"""
    result = await sysop.code().execute_code("print('ok')", language="python")
    assert_op_ok(result)
    assert "ok" in result.data.stdout


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_002",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_002(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：显式 language='python' 执行成功。"""
    result = await sysop.code().execute_code("print(1)", language="python")
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_003",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_003(rust: Any, sysop: Any) -> None:
    """PYBIND-014 边界：不支持语言返回 code==199000。"""
    result = await sysop.code().execute_code("x", language="ruby")
    assert result.code == SYS_OPERATION_ERROR
    assert "ruby is not supported" in result.message


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_004",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_004(rust: Any, sysop: Any) -> None:
    """PYBIND-014 边界：空 code 返回合法结果对象（0 或 199000）。"""
    result = await sysop.code().execute_code("")
    assert isinstance(result, rust.ExecuteCodeResult)
    assert result.code in (0, SYS_OPERATION_ERROR)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_005",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_005(rust: Any, sysop: Any) -> None:
    """PYBIND-014 边界：timeout=0 返回合法结果对象（0 或 199000）。"""
    result = await sysop.code().execute_code("print(1)", timeout=0)
    assert isinstance(result, rust.ExecuteCodeResult)
    assert result.code in (0, SYS_OPERATION_ERROR)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_006",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_006(rust: Any, sysop: Any) -> None:
    """PYBIND-014 异常：timeout=-1 越界抛 OverflowError。"""
    with pytest.raises(OverflowError, match="can't convert negative int to unsigned"):
        await sysop.code().execute_code("x", timeout=-1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_007",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_007(rust: Any, sysop: Any) -> None:
    """PYBIND-014 边界：data.exit_code 恒为 int 且可取得进程退出码 3。"""
    result = await sysop.code().execute_code("import sys\nsys.exit(3)")
    assert_op_ok(result)
    assert isinstance(result.data.exit_code, int)
    assert result.data.exit_code == 3


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_008",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_014_008(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-014 边界：cwd 被接受但忽略，子进程仍在卡片 work_dir 运行（D-16 known-gap）。"""
    result = await sysop.code().execute_code(
        "import os\nprint(os.getcwd())", cwd="/"
    )
    assert_op_ok(result)
    reported_cwd = os.path.normcase(result.data.stdout.strip())
    assert os.path.normcase(str(tmp_workdir)) in reported_cwd


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_009",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_009(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：cwd=str 显式传入被接受。"""
    result = await sysop.code().execute_code("print(1)", cwd="/tmp")
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_010",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_010(rust: Any, sysop: Any) -> None:
    """PYBIND-014 异常：code=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="code"):
        await sysop.code().execute_code(123)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_011",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_011(rust: Any, sysop: Any) -> None:
    """PYBIND-014 异常：language=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="language"):
        await sysop.code().execute_code("x", language=1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_012",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_012(rust: Any, sysop: Any) -> None:
    """PYBIND-014 边界：timeout 大值 3600 被接受。"""
    result = await sysop.code().execute_code("print(1)", timeout=3600)
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_013",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
@pytest.mark.known_gap
async def test_tc_if_pybind_surface_014_013(rust: Any, sysop: Any) -> None:
    """PYBIND-014 边界：顶层 code 与进程退出码分离（D-17 known-gap）。"""
    result = await sysop.code().execute_code("import sys;sys.exit(3)")
    assert result.code == 0
    assert result.data.exit_code == 3


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_014",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_014(rust: Any, sysop: Any) -> None:
    """PYBIND-014 边界：timeout=1 秒可执行。"""
    result = await sysop.code().execute_code("print(1)", timeout=1)
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_015",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_015(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：返回 ExecuteCodeResult 且 code==0。"""
    result = await sysop.code().execute_code("print(1)")
    assert isinstance(result, rust.ExecuteCodeResult)
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_016",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_016(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：stdout 为 str。"""
    result = await sysop.code().execute_code("print('abc')")
    assert result.code == 0
    assert isinstance(result.data.stdout, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_017",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_017(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：stderr 为 str。"""
    result = await sysop.code().execute_code("print(1)")
    assert result.code == 0
    assert isinstance(result.data.stderr, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_018",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_018(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：exit_code 为 int 且成功时为 0。"""
    result = await sysop.code().execute_code("print(1)")
    assert result.code == 0
    assert isinstance(result.data.exit_code, int)
    assert result.data.exit_code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_019",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_019(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：顶层 code==0。"""
    result = await sysop.code().execute_code("print(1)")
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_020",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_020(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：多行代码执行成功。"""
    result = await sysop.code().execute_code("a=1\nprint(a)")
    assert result.code == 0
    assert "1" in result.data.stdout


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_021",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_021(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：中文输出代码执行成功。"""
    result = await sysop.code().execute_code("print('你好')")
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_022",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_022(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：language='python' 小写被接受。"""
    result = await sysop.code().execute_code("print(1)", language="python")
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_023",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_023(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：不显式传 timeout 时使用默认值并成功。"""
    result = await sysop.code().execute_code("print(1)")
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_024",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_024(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：cwd=None 被接受。"""
    result = await sysop.code().execute_code("print(1)", cwd=None)
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_025",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_025(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：含转义引号的代码执行成功。"""
    result = await sysop.code().execute_code('print("a\\"b")')
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_026",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_026(rust: Any, sysop: Any) -> None:
    """PYBIND-014 正常：算术输出执行成功。"""
    result = await sysop.code().execute_code("print(1+2)")
    assert result.code == 0
    assert "3" in result.data.stdout


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_027",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_027(rust: Any, sysop: Any) -> None:
    """PYBIND-014 异常：缺少必填 code 抛 TypeError。"""
    with pytest.raises(TypeError, match="code"):
        await sysop.code().execute_code()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_028",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_028(rust: Any, sysop: Any) -> None:
    """PYBIND-014 异常：timeout='10' 抛 TypeError。"""
    with pytest.raises(TypeError, match="timeout"):
        await sysop.code().execute_code("x", timeout="10")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_029",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_029(rust: Any, sysop: Any) -> None:
    """PYBIND-014 边界：1024 字符代码返回合法结果对象（0 或 199000）。"""
    code = "print('" + "a" * 1015 + "')"
    assert len(code) == 1024
    result = await sysop.code().execute_code(code)
    assert isinstance(result, rust.ExecuteCodeResult)
    assert result.code in (0, SYS_OPERATION_ERROR)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_014_030",
    testpoint_ref="TP-IF-014",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_014_030(rust: Any, sysop: Any) -> None:
    """PYBIND-014 异常：cwd=list 抛 TypeError。"""
    with pytest.raises(TypeError, match="cwd"):
        await sysop.code().execute_code("x", cwd=[])


# ---------------------------------------------------------------------------
# TP-IF-015 execute_cmd（IF-PYBIND-015）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_001",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_001(rust: Any, sysop: Any) -> None:
    """PYBIND-015 正常：echo 命令执行成功且 stdout 含 hi。"""
    result = await sysop.shell().execute_cmd("echo hi")
    assert_op_ok(result)
    assert "hi" in result.data.stdout


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_002",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_002(rust: Any, sysop: Any) -> None:
    """PYBIND-015 边界：空命令返回 code==199000。"""
    result = await sysop.shell().execute_cmd("")
    assert_op_error(result, SYS_OPERATION_ERROR)
    assert "command cannot be empty" in result.message


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_003",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_003(rust: Any, sysop: Any) -> None:
    """PYBIND-015 异常：command=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="command"):
        await sysop.shell().execute_cmd(123)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_004",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_004(rust: Any, sysop: Any) -> None:
    """PYBIND-015 边界：cwd='/' 生效且命令执行结果 code==0。"""
    result = await sysop.shell().execute_cmd("pwd", cwd="/")
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_005",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_005(rust: Any, sysop: Any) -> None:
    """PYBIND-015 异常：timeout=-1 越界抛 OverflowError。"""
    with pytest.raises(OverflowError, match="can't convert negative int to unsigned"):
        await sysop.shell().execute_cmd("x", timeout=-1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_006",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_006(rust: Any, sysop: Any) -> None:
    """PYBIND-015 正常：不显式传 timeout 时使用默认值并成功。"""
    result = await sysop.shell().execute_cmd("echo hi")
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_007",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_007(rust: Any, sysop: Any) -> None:
    """PYBIND-015 正常：返回 ExecuteCodeResult 形状（复用执行结果）。"""
    result = await sysop.shell().execute_cmd("echo hi")
    assert isinstance(result, rust.ExecuteCodeResult)
    assert hasattr(result.data, "exit_code")
    assert hasattr(result.data, "stdout")
    assert hasattr(result.data, "stderr")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_008",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_008(rust: Any, sysop: Any) -> None:
    """PYBIND-015 异常：cwd=int 抛 TypeError。"""
    with pytest.raises(TypeError, match="cwd"):
        await sysop.shell().execute_cmd("x", cwd=1)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_009",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_009(rust: Any, sysop: Any) -> None:
    """PYBIND-015 正常：返回 ExecuteCodeResult 且 code==0。"""
    result = await sysop.shell().execute_cmd("echo hi")
    assert isinstance(result, rust.ExecuteCodeResult)
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_010",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_010(rust: Any, sysop: Any) -> None:
    """PYBIND-015 正常：exit_code 为 int。"""
    result = await sysop.shell().execute_cmd("echo hi")
    assert result.code == 0
    assert isinstance(result.data.exit_code, int)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_011",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_011(rust: Any, sysop: Any) -> None:
    """PYBIND-015 正常：stdout 为 str。"""
    result = await sysop.shell().execute_cmd("echo hi")
    assert result.code == 0
    assert isinstance(result.data.stdout, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_012",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_012(rust: Any, sysop: Any) -> None:
    """PYBIND-015 正常：顶层 code==0。"""
    result = await sysop.shell().execute_cmd("echo hi")
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_013",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_013(rust: Any, sysop: Any) -> None:
    """PYBIND-015 正常：复合命令执行成功。"""
    result = await sysop.shell().execute_cmd("echo a && echo b")
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_014",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_014(rust: Any, sysop: Any) -> None:
    """PYBIND-015 正常：cwd 显式传入有效。"""
    result = await sysop.shell().execute_cmd("echo hi", cwd="/")
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_015",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_015(rust: Any, sysop: Any) -> None:
    """PYBIND-015 正常：timeout 显式 10 秒执行成功。"""
    result = await sysop.shell().execute_cmd("echo hi", timeout=10)
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_016",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_016(rust: Any, sysop: Any) -> None:
    """PYBIND-015 异常：缺少必填 command 抛 TypeError。"""
    with pytest.raises(TypeError, match="command"):
        await sysop.shell().execute_cmd()


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_017",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_017(rust: Any, sysop: Any) -> None:
    """PYBIND-015 异常：timeout='10' 抛 TypeError。"""
    with pytest.raises(TypeError, match="timeout"):
        await sysop.shell().execute_cmd("x", timeout="10")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_018",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_018(rust: Any, sysop: Any) -> None:
    """PYBIND-015 边界：cwd=None 返回合法结果对象（0 或 199000）。"""
    result = await sysop.shell().execute_cmd("echo hi", cwd=None)
    assert isinstance(result, rust.ExecuteCodeResult)
    assert result.code in (0, SYS_OPERATION_ERROR)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_019",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_019(rust: Any, sysop: Any) -> None:
    """PYBIND-015 边界：unicode 命令返回合法结果对象（0 或 199000）。"""
    result = await sysop.shell().execute_cmd("echo 你好")
    assert isinstance(result, rust.ExecuteCodeResult)
    assert result.code in (0, SYS_OPERATION_ERROR)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_015_020",
    testpoint_ref="TP-IF-015",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_015_020(rust: Any, sysop: Any) -> None:
    """PYBIND-015 边界：256 字符命令返回合法结果对象（0 或 199000）。"""
    result = await sysop.shell().execute_cmd("echo " + "a" * 250)
    assert isinstance(result, rust.ExecuteCodeResult)
    assert result.code in (0, SYS_OPERATION_ERROR)


# ---------------------------------------------------------------------------
# TP-IF-016 结果对象（IF-PYBIND-016）
# ---------------------------------------------------------------------------


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_016_001",
    testpoint_ref="TP-IF-016",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_016_001(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-016 正常：read_file 返回 ReadFileResult，含 code/message/data。"""
    _prepare_file(tmp_workdir, "tmp/f", "body")
    result = await sysop.fs().read_file("tmp/f")
    assert isinstance(result, rust.ReadFileResult)
    assert hasattr(result, "code")
    assert hasattr(result, "message")
    assert hasattr(result, "data")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_016_002",
    testpoint_ref="TP-IF-016",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_016_002(rust: Any, sysop: Any) -> None:
    """PYBIND-016 正常：execute_code 返回 ExecuteCodeResult，data 三字段齐全。"""
    result = await sysop.code().execute_code("print(1)")
    assert isinstance(result, rust.ExecuteCodeResult)
    assert hasattr(result.data, "exit_code")
    assert hasattr(result.data, "stdout")
    assert hasattr(result.data, "stderr")


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_016_003",
    testpoint_ref="TP-IF-016",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_016_003(rust: Any, sysop: Any) -> None:
    """PYBIND-016 边界：ReadFileResult 失败时 data 为 None。"""
    result = await sysop.fs().read_file("")
    assert result.code == SYS_OPERATION_ERROR
    assert result.data is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_016_004",
    testpoint_ref="TP-IF-016",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_016_004(rust: Any, sysop: Any) -> None:
    """PYBIND-016 边界：ExecuteCodeData 不存在 content 字段。"""
    result = await sysop.code().execute_code("print(1)")
    assert_op_ok(result)
    assert getattr(result.data, "content", None) is None


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_016_005",
    testpoint_ref="TP-IF-016",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_016_005(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-016 边界：ReadFileResult.code 成功时为 int 0。"""
    _prepare_file(tmp_workdir, "tmp/f", "body")
    result = await sysop.fs().read_file("tmp/f")
    assert isinstance(result.code, int)
    assert result.code == 0


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_016_006",
    testpoint_ref="TP-IF-016",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_016_006(rust: Any, sysop: Any, tmp_workdir: Path) -> None:
    """PYBIND-016 正常：ReadFileData 含 path/content/mode 字段。"""
    target = _prepare_file(tmp_workdir, "tmp/f", "body")
    result = await sysop.fs().read_file(str(target))
    assert_op_ok(result)
    assert isinstance(result.data, rust.ReadFileData)
    assert os.path.normcase(result.data.path) == os.path.normcase(str(target))
    assert result.data.content == "body"
    assert result.data.mode == "text"


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_016_007",
    testpoint_ref="TP-IF-016",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_016_007(rust: Any, sysop: Any) -> None:
    """PYBIND-016 正常：ExecuteCodeData 含 exit_code/stdout/stderr 字段。"""
    result = await sysop.code().execute_code("print(1)")
    assert_op_ok(result)
    assert isinstance(result.data, rust.ExecuteCodeData)
    assert isinstance(result.data.exit_code, int)
    assert isinstance(result.data.stdout, str)
    assert isinstance(result.data.stderr, str)


@pytest.mark.tc(
    tc_id="TC_IF_PYBIND_SURFACE_016_008",
    testpoint_ref="TP-IF-016",
    design_id=DESIGN_ID,
)
async def test_tc_if_pybind_surface_016_008(rust: Any, sysop: Any) -> None:
    """PYBIND-016 边界：失败调用仍返回 ExecuteCodeResult 且 message 为 str。"""
    result = await sysop.code().execute_code("")
    assert isinstance(result, rust.ExecuteCodeResult)
    assert isinstance(result.message, str)
