"""
距离测算工具 — distance_straight, distance_driving.

distance_straight uses local Haversine formula (no API call).
distance_driving uses geocode + simplified driving API for quick estimates.
"""

import json
import logging


from openjiuwen.core.foundation.tool.base import ToolCard
from openjiuwen.core.foundation.tool.function.function import LocalFunction

from .amap_client import (
    amap_get, amap_error_result, geocode_address,
    haversine_distance, parse_location, format_distance, format_duration,
)

logger = logging.getLogger(__name__)


# ─── distance_straight ────────────────────────────────────────────

def distance_straight(origin: str, destination: str) -> str:
    """两点直线距离 — 本地 Haversine 计算，无需 API。"""
    origin_pt = parse_location(origin)
    dest_pt = parse_location(destination)

    if not origin_pt:
        return json.dumps({"error": f"起点格式错误，应为'经度,纬度'如'108.9,34.2'，收到: '{origin}'"}, ensure_ascii=False)
    if not dest_pt:
        return json.dumps({"error": f"终点格式错误，应为'经度,纬度'如'116.4,39.9'，收到: '{destination}'"}, ensure_ascii=False)

    dist_km = haversine_distance(origin_pt[0], origin_pt[1], dest_pt[0], dest_pt[1])

    result = {
        "origin": origin,
        "destination": destination,
        "distance_km": round(dist_km, 2),
    }
    return json.dumps(result, ensure_ascii=False)


# ─── distance_driving ──────────────────────────────────────────────

def distance_driving(origin: str, destination: str, city: str = "") -> str:
    """行驶距离估算 — 只算真实行车里程和耗时，不返回详细步骤。"""
    origin_loc = geocode_address(origin, city)
    if not origin_loc:
        return json.dumps({"error": f"无法解析起点 '{origin}'"}, ensure_ascii=False)

    dest_loc = geocode_address(destination, city)
    if not dest_loc:
        return json.dumps({"error": f"无法解析终点 '{destination}'"}, ensure_ascii=False)

    params = {
        "origin": origin_loc,
        "destination": dest_loc,
        "strategy": 10,  # 综合推荐
    }

    try:
        data = amap_get("v5/direction/driving", params)
        paths = data.get("route", {}).get("paths", [])
        if not paths:
            return json.dumps({"error": "未找到路线"}, ensure_ascii=False)

        path = paths[0]
        total_dist = int(path.get("distance", 0))
        total_time_raw = path.get("time")

        dist_km = total_dist / 1000
        if total_time_raw and total_time_raw != "0":
            total_time = int(total_time_raw)
            duration_min = total_time // 60
        else:
            duration_min = int(dist_km / 30 * 60)

        cost = path.get("cost", {})
        toll = cost.get("toll", "0")

        result = {
            "origin": origin,
            "destination": destination,
            "distance_km": round(dist_km, 1),
            "duration_min": duration_min,
            "toll": toll if toll != "0" else None,
        }
        return json.dumps(result, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("distance_driving", e)


# ─── Factory ──────────────────────────────────────────────────────

def create_distance_tools() -> list[LocalFunction]:
    """Create 2 distance LocalFunction tools."""
    tools = []

    tools.append(LocalFunction(
        card=ToolCard(
            id="distance_straight",
            name="distance_straight",
            description="直线距离计算：两点经纬度之间地表直线公里数。快速粗估远近，无需完整路线。输入必须是经纬度坐标格式。",
            input_params={
                "type": "object",
                "properties": {
                    "origin": {"type": "string", "description": "起点坐标，格式'经度,纬度'，如'108.9,34.2'"},
                    "destination": {"type": "string", "description": "终点坐标，格式'经度,纬度'，如'116.4,39.9'"},
                },
                "required": ["origin", "destination"],
            },
        ),
        func=distance_straight,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="distance_driving",
            name="distance_driving",
            description="行驶距离估算：输入起点终点地名，返回真实行车里程、耗时和收费。轻量化快速估算，不返回详细步骤。",
            input_params={
                "type": "object",
                "properties": {
                    "origin": {"type": "string", "description": "起点地名，如'西安'"},
                    "destination": {"type": "string", "description": "终点地名，如'北京'"},
                    "city": {"type": "string", "description": "城市名，提高精度"},
                },
                "required": ["origin", "destination"],
            },
        ),
        func=distance_driving,
    ))

    return tools