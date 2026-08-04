"""
行政区域工具 — district.

Query province/city/district boundaries, sub-districts, and city center coordinates.
"""

import json
import logging


from openjiuwen.core.foundation.tool.base import ToolCard
from openjiuwen.core.foundation.tool.function.function import LocalFunction

from .amap_client import amap_get, amap_error_result

logger = logging.getLogger(__name__)


def district(keywords: str = "", subdistrict: int = 1, level: str = "") -> str:
    """行政区查询 — 全国省市区县边界、下级子区域、城市编码和中心坐标。"""
    params = {"subdistrict": subdistrict}
    if keywords:
        params["keywords"] = keywords
    if level:
        params["level"] = level

    try:
        data = amap_get("v3/config/district", params)
        districts_raw = data.get("districts", [])

        def _parse_district(d):
            children = []
            for c in d.get("districts", []):
                children.append(_parse_district(c))
            return {
                "name": d.get("name", ""),
                "adcode": d.get("adcode", ""),
                "center": d.get("center", ""),
                "level": d.get("level", ""),
                "children": children,
            }

        results = [_parse_district(d) for d in districts_raw]

        return json.dumps({"districts": results}, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("district", e)


def create_district_tools() -> list[LocalFunction]:
    """Create 1 district LocalFunction tool."""
    tools = []

    tools.append(LocalFunction(
        card=ToolCard(
            id="district",
            name="district",
            description="行政区查询：查询全国省市区县边界、下级子区域、城市编码和中心坐标。适用于范围筛选（如只规划西安市内路线）、跨城行程判断。",
            input_params={
                "type": "object",
                "properties": {
                    "keywords": {"type": "string", "description": "查询关键词，如'西安'、'广东'。留空返回全国省列表"},
                    "subdistrict": {"type": "integer", "description": "子级深度: 0=不返回子级, 1=返回下一级, 2=返回下两级, 3=返回下三级", "default": 1},
                    "level": {"type": "string", "description": "层级过滤: country/province/city/district"},
                },
                "required": [],
            },
        ),
        func=district,
    ))

    return tools