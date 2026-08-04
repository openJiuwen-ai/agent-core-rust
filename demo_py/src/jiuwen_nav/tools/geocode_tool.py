"""
地址解析工具 — geocode, regeocode, batch_geo.

All tools use amap_client for unified API access.
"""

import json
import logging


from openjiuwen.core.foundation.tool.base import ToolCard
from openjiuwen.core.foundation.tool.function.function import LocalFunction

from .amap_client import amap_get, amap_error_result

logger = logging.getLogger(__name__)


# ─── geocode ────────────────────────────────────────────────────

def geocode(address: str, city: str = "") -> str:
    """地址→坐标+结构化地址。将文字地址转为经纬度和标准地址信息。"""
    params = {"address": address}
    if city:
        params["city"] = city

    try:
        data = amap_get("v3/geocode/geo", params)
        geocodes = data.get("geocodes", [])
        if not geocodes:
            return json.dumps({"error": f"未找到地址 '{address}' 的坐标"}, ensure_ascii=False)

        geo = geocodes[0]
        result = {
            "formatted_address": geo.get("formatted_address", ""),
            "province": geo.get("province", ""),
            "city": geo.get("city", ""),
            "district": geo.get("district", ""),
            "street": geo.get("street", "") + geo.get("streetNumber", ""),
            "location": geo.get("location", ""),
            "level": geo.get("level", ""),
            "building": geo.get("building", {}).get("name", "") if isinstance(geo.get("building"), dict) else "",
        }
        return json.dumps(result, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("geocode", e)


# ─── regeocode ────────────────────────────────────────────────────

def regeocode(location: str, radius: int = 1000) -> str:
    """经纬度→地址+附近POI。将坐标转为可读地址和周边兴趣点。"""
    params = {"location": location, "radius": radius, "extensions": "all"}

    try:
        data = amap_get("v3/geocode/regeo", params)
        regeocode_data = data.get("regeocode", {})
        if not regeocode_data:
            return json.dumps({"error": f"未找到坐标 '{location}' 对应的地址"}, ensure_ascii=False)

        addr_comp = regeocode_data.get("addressComponent", {})
        pois_raw = regeocode_data.get("pois", [])

        pois = []
        for p in pois_raw[:10]:
            pois.append({
                "name": p.get("name", ""),
                "distance": p.get("distance", ""),
                "type": p.get("type", ""),
                "location": p.get("location", ""),
                "address": p.get("address", ""),
            })

        result = {
            "formatted_address": regeocode_data.get("formatted_address", ""),
            "province": addr_comp.get("province", ""),
            "city": addr_comp.get("city", ""),
            "district": addr_comp.get("district", ""),
            "street": addr_comp.get("street", "") + addr_comp.get("streetNumber", ""),
            "pois": pois,
        }
        return json.dumps(result, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("regeocode", e)


# ─── batch_geo ────────────────────────────────────────────────────

def batch_geo(addresses: str, city: str = "") -> str:
    """批量地址编码。一次性转换多条地址为坐标，地址间用分号分隔。"""
    # Split addresses by semicolon or comma (高德批量接口用 | 分隔)
    addr_list = [a.strip() for a in addresses.replace(";", "|").replace("\n", "|").split("|") if a.strip()]
    if not addr_list:
        return json.dumps({"error": "地址列表为空"}, ensure_ascii=False)

    # 高德批量接口：地址用 | 连接
    batch_addr = "|".join(addr_list)
    params = {"address": batch_addr}
    if city:
        params["city"] = city

    try:
        data = amap_get("v3/geocode/batchgeo", params)
        geocodes = data.get("geocodes", [])

        results = []
        for i, geo in enumerate(geocodes):
            results.append({
                "address": addr_list[i] if i < len(addr_list) else "",
                "formatted_address": geo.get("formatted_address", ""),
                "location": geo.get("location", ""),
                "level": geo.get("level", ""),
            })

        return json.dumps({"results": results, "count": len(results)}, ensure_ascii=False)
    except Exception as e:
        # Fallback: try individual geocoding if batch fails
        results = []
        for addr in addr_list[:20]:
            try:
                single_data = amap_get("v3/geocode/geo", {"address": addr, "city": city})
                geocodes_single = single_data.get("geocodes", [])
                if geocodes_single:
                    geo = geocodes_single[0]
                    results.append({
                        "address": addr,
                        "formatted_address": geo.get("formatted_address", ""),
                        "location": geo.get("location", ""),
                    })
                else:
                    results.append({"address": addr, "error": "未找到坐标"})
            except Exception:
                results.append({"address": addr, "error": "解析失败"})
        return json.dumps({"results": results, "count": len(results)}, ensure_ascii=False)


# ─── Factory ──────────────────────────────────────────────────────

def create_geocode_tools() -> list[LocalFunction]:
    """Create 3 geocode LocalFunction tools."""
    tools = []

    tools.append(LocalFunction(
        card=ToolCard(
            id="geocode",
            name="geocode",
            description="地理编码：将文字地址转为经纬度坐标和标准结构化地址。输入地名或地址，返回省市区街道、精确坐标、地址级别。适用于路线规划前的地址标准化。",
            input_params={
                "type": "object",
                "properties": {
                    "address": {"type": "string", "description": "地址或地名，如'天安门'、'西安锦业路华为黎曼实验室'"},
                    "city": {"type": "string", "description": "城市名，提高精度，如'北京'、'西安'"},
                },
                "required": ["address"],
            },
        ),
        func=geocode,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="regeocode",
            name="regeocode",
            description="逆地理编码：将经纬度坐标转为可读文字地址和附近POI兴趣点。适用于GPS定位反推当前位置、坐标点位解析。",
            input_params={
                "type": "object",
                "properties": {
                    "location": {"type": "string", "description": "经纬度坐标，格式'经度,纬度'，如'108.9,34.2'"},
                    "radius": {"type": "integer", "description": "搜索半径（米），默认1000", "default": 1000},
                },
                "required": ["location"],
            },
        ),
        func=regeocode,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="batch_geo",
            name="batch_geo",
            description="批量地理编码：一次转换多条地址为坐标。地址间用分号或竖线分隔。适合多地点行程规划、批量点位导入。",
            input_params={
                "type": "object",
                "properties": {
                    "addresses": {"type": "string", "description": "多个地址，用分号分隔，如'天安门;颐和园;故宫'"},
                    "city": {"type": "string", "description": "城市名，提高精度"},
                },
                "required": ["addresses"],
            },
        ),
        func=batch_geo,
    ))

    return tools