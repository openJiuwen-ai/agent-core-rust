"""
POI 搜索工具 — poi_around, poi_text, poi_detail.

Around: radius-based nearby search.
Text: keyword-based global search.
Detail: full POI information by ID.
"""

import json
import logging


from openjiuwen.core.foundation.tool.base import ToolCard
from openjiuwen.core.foundation.tool.function.function import LocalFunction

from .amap_client import amap_get, amap_error_result, geocode_address

logger = logging.getLogger(__name__)


# ─── poi_around ────────────────────────────────────────────────

def poi_around(location: str, radius: int = 3000, types: str = "") -> str:
    """周边POI搜索 — 指定中心坐标和半径，搜索附近酒店/加油站/停车场/餐厅等。"""
    params = {
        "location": location,
        "radius": radius,
        "offset": 20,
    }
    if types:
        params["types"] = types

    try:
        data = amap_get("v3/place/around", params)
        pois_raw = data.get("pois", [])

        pois = []
        for p in pois_raw:
            pois.append({
                "name": p.get("name", ""),
                "distance": p.get("distance", ""),
                "address": p.get("address", ""),
                "tel": p.get("tel", ""),
                "rating": p.get("rating", ""),
                "location": p.get("location", ""),
                "type": p.get("type", ""),
                "id": p.get("id", ""),
            })

        return json.dumps({"pois": pois, "count": len(pois)}, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("poi_around", e)


# ─── poi_text ────────────────────────────────────────────────

def poi_text(keywords: str, city: str = "", citylimit: bool = False) -> str:
    """关键字全局POI搜索 — 全国模糊搜索，不限中心点。"""
    params = {
        "keywords": keywords,
        "offset": 20,
    }
    if city:
        params["city"] = city
    if citylimit:
        params["citylimit"] = "true"

    try:
        data = amap_get("v3/place/text", params)
        pois_raw = data.get("pois", [])

        pois = []
        for p in pois_raw:
            pois.append({
                "name": p.get("name", ""),
                "address": p.get("address", ""),
                "tel": p.get("tel", ""),
                "location": p.get("location", ""),
                "type": p.get("type", ""),
                "id": p.get("id", ""),
            })

        return json.dumps({"pois": pois, "count": len(pois)}, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("poi_text", e)


# ─── poi_detail ────────────────────────────────────────────────

def poi_detail(id: str) -> str:
    """POI详情查询 — 通过POI唯一ID获取完整信息：营业时间、楼层、配套设施等。"""
    params = {"id": id}

    try:
        data = amap_get("v3/place/detail", params)
        pois_raw = data.get("pois", [])

        if not pois_raw:
            return json.dumps({"error": f"未找到POI '{id}'"}, ensure_ascii=False)

        p = pois_raw[0]
        result = {
            "name": p.get("name", ""),
            "address": p.get("address", ""),
            "tel": p.get("tel", ""),
            "location": p.get("location", ""),
            "type": p.get("type", ""),
            "rating": p.get("rating", ""),
            "biz_ext": p.get("biz_ext", {}),
            "id": p.get("id", ""),
        }
        return json.dumps(result, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("poi_detail", e)


# ─── Factory ──────────────────────────────────────────────────────

def create_poi_tools() -> list[LocalFunction]:
    """Create 3 POI LocalFunction tools."""
    tools = []

    tools.append(LocalFunction(
        card=ToolCard(
            id="poi_around",
            name="poi_around",
            description="周边POI搜索：指定中心坐标和半径搜索附近兴趣点。支持分类过滤（酒店/加油站/停车场/餐厅/医院/充电桩）。适用于到达目的地后就近找停车场、充电桩、餐厅。",
            input_params={
                "type": "object",
                "properties": {
                    "location": {"type": "string", "description": "中心坐标，格式'经度,纬度'，如'108.9,34.2'"},
                    "radius": {"type": "integer", "description": "搜索半径（米），默认3000", "default": 3000},
                    "types": {"type": "string", "description": "分类关键词: 酒店/加油站/停车场/餐厅/医院/充电桩/银行/超市"},
                },
                "required": ["location"],
            },
        ),
        func=poi_around,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="poi_text",
            name="poi_text",
            description="关键字全局POI搜索：不限中心点，全国模糊搜索。如搜'西安华为研究所'、'西安北站停车场'。",
            input_params={
                "type": "object",
                "properties": {
                    "keywords": {"type": "string", "description": "搜索关键词，如'西安华为研究所'、'星巴克'"},
                    "city": {"type": "string", "description": "限定城市，如'西安'"},
                    "citylimit": {"type": "boolean", "description": "是否严格限定在指定城市内", "default": False},
                },
                "required": ["keywords"],
            },
        ),
        func=poi_text,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="poi_detail",
            name="poi_detail",
            description="POI详情查询：通过POI唯一ID获取完整信息（营业时间、楼层、配套设施、实景信息）。先用poi_around或poi_text获取ID，再查详情。",
            input_params={
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "POI唯一ID，从poi_around或poi_text结果中获取"},
                },
                "required": ["id"],
            },
        ),
        func=poi_detail,
    ))

    return tools