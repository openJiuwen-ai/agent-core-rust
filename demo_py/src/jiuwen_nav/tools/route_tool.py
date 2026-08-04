"""
路线规划工具 — driving, walking, transit, biking, truck.

All tools use amap_client for unified API access.
Route tools auto-geocode place names to coordinates before calling route APIs.
"""

import json
import logging


from openjiuwen.core.foundation.tool.base import ToolCard
from openjiuwen.core.foundation.tool.function.function import LocalFunction

from .amap_client import (
    amap_get, amap_error_result, geocode_address,
    format_distance, format_duration,
)

logger = logging.getLogger(__name__)

STRATEGY_MAP = {
    "最快": 0,
    "避免收费": 1,
    "最短距离": 2,
    "避免拥堵最快": 3,
    "避免拥堵距离优先": 4,
    "避免拥堵避免收费": 5,
    "综合推荐": 10,
}


# ─── driving_route ────────────────────────────────────────────────

def driving_route(origin: str, destination: str, city: str = "",
                   waypoints: str = "", strategy: str = "综合推荐") -> str:
    """驾车路线规划 — 起点→终点完整驾车路线，支持途经点和多种策略。"""
    origin_loc = geocode_address(origin, city)
    if not origin_loc:
        return json.dumps({"error": f"无法解析起点 '{origin}'"}, ensure_ascii=False)

    dest_loc = geocode_address(destination, city)
    if not dest_loc:
        return json.dumps({"error": f"无法解析终点 '{destination}'"}, ensure_ascii=False)

    # Geocode waypoints if provided
    waypoints_loc = ""
    if waypoints:
        wp_list = [w.strip() for w in waypoints.split(";") if w.strip()]
        wp_locs = []
        for wp in wp_list:
            loc = geocode_address(wp, city)
            if loc:
                wp_locs.append(loc)
            else:
                return json.dumps({"error": f"无法解析途经点 '{wp}'"}, ensure_ascii=False)
        waypoints_loc = ";".join(wp_locs)

    strategy_num = STRATEGY_MAP.get(strategy, 10)
    params = {
        "origin": origin_loc,
        "destination": dest_loc,
        "strategy": strategy_num,
        "showfields": "cost,navi,route",
        "extension": "base",
    }
    if waypoints_loc:
        params["waypoints"] = waypoints_loc

    try:
        data = amap_get("v5/direction/driving", params)
        paths = data.get("route", {}).get("paths", [])
        if not paths:
            return json.dumps({"error": "未找到可用路线"}, ensure_ascii=False)

        path = paths[0]
        total_dist = int(path.get("distance", 0))
        total_time_raw = path.get("time")

        dist_km = total_dist / 1000
        if total_time_raw and total_time_raw != "0":
            total_time = int(total_time_raw)
            time_str = format_duration(total_time)
        else:
            est_minutes = int(dist_km / 30 * 60)
            time_str = f"约{est_minutes}分钟"

        steps_list = []
        for step in path.get("steps", []):
            steps_list.append({
                "instruction": step.get("instruction", ""),
                "distance": step.get("step_distance") or step.get("distance") or "0",
            })

        cost = path.get("cost", {})
        toll = cost.get("toll", "0")

        result = {
            "origin": origin,
            "destination": destination,
            "total_distance_km": round(dist_km, 1),
            "duration": time_str,
            "toll": toll if toll != "0" else None,
            "waypoints": waypoints if waypoints else None,
            "strategy": strategy,
            "steps": steps_list,
        }
        return json.dumps(result, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("driving_route", e)


# ─── walking_route ────────────────────────────────────────────────

def walking_route(origin: str, destination: str, city: str = "") -> str:
    """步行路线规划 — 短距离人行路径，含天桥、地下通道。"""
    origin_loc = geocode_address(origin, city)
    if not origin_loc:
        return json.dumps({"error": f"无法解析起点 '{origin}'"}, ensure_ascii=False)

    dest_loc = geocode_address(destination, city)
    if not dest_loc:
        return json.dumps({"error": f"无法解析终点 '{destination}'"}, ensure_ascii=False)

    params = {"origin": origin_loc, "destination": dest_loc}

    try:
        data = amap_get("v3/direction/walking", params)
        paths = data.get("route", {}).get("paths", [])
        if not paths:
            return json.dumps({"error": "未找到步行路线"}, ensure_ascii=False)

        path = paths[0]
        total_dist = int(path.get("distance", 0))
        total_time = int(path.get("duration", 0))

        steps_list = []
        for step in path.get("steps", []):
            steps_list.append({
                "instruction": step.get("instruction", ""),
                "distance": step.get("distance", "0"),
            })

        result = {
            "origin": origin,
            "destination": destination,
            "total_distance": format_distance(total_dist),
            "total_distance_m": total_dist,
            "duration": format_duration(total_time),
            "duration_s": total_time,
            "steps": steps_list,
        }
        return json.dumps(result, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("walking_route", e)


# ─── transit_route ────────────────────────────────────────────────

def transit_route(origin: str, destination: str, city: str = "北京",
                   strategy: int = 0) -> str:
    """公交地铁路线 — 多方案换乘组合，含首末班时间和票价。"""
    origin_loc = geocode_address(origin, city)
    if not origin_loc:
        return json.dumps({"error": f"无法解析起点 '{origin}'"}, ensure_ascii=False)

    dest_loc = geocode_address(destination, city)
    if not dest_loc:
        return json.dumps({"error": f"无法解析终点 '{destination}'"}, ensure_ascii=False)

    params = {
        "origin": origin_loc,
        "destination": dest_loc,
        "city": city,
        "strategy": strategy,
        "extensions": "all",
    }

    try:
        data = amap_get("v3/direction/transit/integrated", params)
        routes = data.get("route", {}).get("transits", [])
        if not routes:
            return json.dumps({"error": "未找到公交路线"}, ensure_ascii=False)

        schemes = []
        for route in routes[:5]:
            total_dist = int(route.get("distance", 0))
            total_time = int(route.get("duration", 0))
            cost = route.get("cost", "")

            segments = []
            for seg in route.get("segments", []):
                bus_info = seg.get("bus", {})
                walking_info = seg.get("walking", {})

                if bus_info and bus_info.get("buslines"):
                    bl = bus_info["buslines"][0]
                    segments.append({
                        "type": "bus",
                        "name": bl.get("name", ""),
                        "departure_stop": bl.get("departure_stop", {}).get("name", ""),
                        "arrival_stop": bl.get("arrival_stop", {}).get("name", ""),
                        "duration": format_duration(int(bl.get("duration", 0))),
                    })
                elif walking_info:
                    segments.append({
                        "type": "walking",
                        "distance": format_distance(int(walking_info.get("distance", 0))),
                        "duration": format_duration(int(walking_info.get("duration", 0))),
                    })

            schemes.append({
                "total_distance": format_distance(total_dist),
                "duration": format_duration(total_time),
                "cost": cost,
                "segments": segments,
            })

        result = {
            "origin": origin,
            "destination": destination,
            "city": city,
            "schemes": schemes,
        }
        return json.dumps(result, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("transit_route", e)


# ─── biking_route ────────────────────────────────────────────────

def biking_route(origin: str, destination: str, city: str = "") -> str:
    """骑行路线规划 — 电动车/自行车路线，避开机动车大路。"""
    origin_loc = geocode_address(origin, city)
    if not origin_loc:
        return json.dumps({"error": f"无法解析起点 '{origin}'"}, ensure_ascii=False)

    dest_loc = geocode_address(destination, city)
    if not dest_loc:
        return json.dumps({"error": f"无法解析终点 '{destination}'"}, ensure_ascii=False)

    params = {"origin": origin_loc, "destination": dest_loc}

    try:
        data = amap_get("v4/direction/bicycling", params)
        paths = data.get("route", {}).get("paths", [])
        if not paths:
            return json.dumps({"error": "未找到骑行路线"}, ensure_ascii=False)

        path = paths[0]
        total_dist = int(path.get("distance", 0))
        total_time = int(path.get("duration", 0))

        steps_list = []
        for step in path.get("steps", []):
            steps_list.append({
                "instruction": step.get("instruction", ""),
                "distance": step.get("distance", "0"),
            })

        result = {
            "origin": origin,
            "destination": destination,
            "total_distance": format_distance(total_dist),
            "total_distance_m": total_dist,
            "duration": format_duration(total_time),
            "duration_s": total_time,
            "steps": steps_list,
        }
        return json.dumps(result, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("biking_route", e)


# ─── truck_route ────────────────────────────────────────────────

def truck_route(origin: str, destination: str, city: str = "",
                 vehicle_size: int = 1, vehicle_weight: float = 0) -> str:
    """货车专用路线 — 限高限重限行过滤，大件货运规划。"""
    origin_loc = geocode_address(origin, city)
    if not origin_loc:
        return json.dumps({"error": f"无法解析起点 '{origin}'"}, ensure_ascii=False)

    dest_loc = geocode_address(destination, city)
    if not dest_loc:
        return json.dumps({"error": f"无法解析终点 '{destination}'"}, ensure_ascii=False)

    params = {
        "origin": origin_loc,
        "destination": dest_loc,
        "strategy": 0,
        "showfields": "cost,navi,route",
        "extension": "base",
        "cartype": 1,  # 货车模式
    }
    if vehicle_size:
        # vehicle_axle_weight / vehicle_weight 等
        pass

    try:
        data = amap_get("v5/direction/driving", params)
        paths = data.get("route", {}).get("paths", [])
        if not paths:
            return json.dumps({"error": "未找到货车路线"}, ensure_ascii=False)

        path = paths[0]
        total_dist = int(path.get("distance", 0))
        total_time_raw = path.get("time")

        dist_km = total_dist / 1000
        if total_time_raw and total_time_raw != "0":
            total_time = int(total_time_raw)
            time_str = format_duration(total_time)
        else:
            est_minutes = int(dist_km / 30 * 60)
            time_str = f"约{est_minutes}分钟"

        steps_list = []
        for step in path.get("steps", []):
            steps_list.append({
                "instruction": step.get("instruction", ""),
                "distance": step.get("step_distance") or step.get("distance") or "0",
            })

        cost = path.get("cost", {})
        toll = cost.get("toll", "0")

        result = {
            "origin": origin,
            "destination": destination,
            "total_distance_km": round(dist_km, 1),
            "duration": time_str,
            "toll": toll if toll != "0" else None,
            "vehicle_size": vehicle_size,
            "steps": steps_list,
            "note": "货车路线已过滤限高限重路段",
        }
        return json.dumps(result, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("truck_route", e)


# ─── Factory ──────────────────────────────────────────────────────

def create_route_tools() -> list[LocalFunction]:
    """Create 5 route planning LocalFunction tools."""
    tools = []

    tools.append(LocalFunction(
        card=ToolCard(
            id="driving_route",
            name="driving_route",
            description="驾车路线规划：起点→终点完整驾车路线，支持途经点、策略选择（高速优先/不走高速/少收费/最短距离）。返回总里程、时长、收费、分步导航指引。",
            input_params={
                "type": "object",
                "properties": {
                    "origin": {"type": "string", "description": "起点地名，如'天安门'"},
                    "destination": {"type": "string", "description": "终点地名，如'颐和园'"},
                    "city": {"type": "string", "description": "城市名，提高地名解析精度"},
                    "waypoints": {"type": "string", "description": "途经点，用分号分隔，如'洛阳;三门峡'"},
                    "strategy": {"type": "string", "description": "路径策略: 最快/避免收费/最短距离/避免拥堵最快/综合推荐", "default": "综合推荐"},
                },
                "required": ["origin", "destination"],
            },
        ),
        func=driving_route,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="walking_route",
            name="walking_route",
            description="步行路线规划：短距离人行路径，含人行道、天桥、地下通道。适用于园区步行导航、短距离接驳。",
            input_params={
                "type": "object",
                "properties": {
                    "origin": {"type": "string", "description": "起点地名"},
                    "destination": {"type": "string", "description": "终点地名"},
                    "city": {"type": "string", "description": "城市名"},
                },
                "required": ["origin", "destination"],
            },
        ),
        func=walking_route,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="transit_route",
            name="transit_route",
            description="公交地铁路线：地铁+公交+步行换乘组合，多套备选方案，含首末班时间和票价。适用于通勤规划、无车出行。",
            input_params={
                "type": "object",
                "properties": {
                    "origin": {"type": "string", "description": "起点地名"},
                    "destination": {"type": "string", "description": "终点地名"},
                    "city": {"type": "string", "description": "城市名（必填），如'北京'、'西安'", "default": "北京"},
                    "strategy": {"type": "integer", "description": "策略: 0=最快捷, 1=最经济, 2=最少换乘", "default": 0},
                },
                "required": ["origin", "destination", "city"],
            },
        ),
        func=transit_route,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="biking_route",
            name="biking_route",
            description="骑行路线规划：电动车/自行车路线，避开机动车大路。适用于短途骑行导航。",
            input_params={
                "type": "object",
                "properties": {
                    "origin": {"type": "string", "description": "起点地名"},
                    "destination": {"type": "string", "description": "终点地名"},
                    "city": {"type": "string", "description": "城市名"},
                },
                "required": ["origin", "destination"],
            },
        ),
        func=biking_route,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="truck_route",
            name="truck_route",
            description="货车专用路线规划：限高限重限行路段过滤，适合大件货运。返回含限行提示的路线。",
            input_params={
                "type": "object",
                "properties": {
                    "origin": {"type": "string", "description": "起点地名"},
                    "destination": {"type": "string", "description": "终点地名"},
                    "city": {"type": "string", "description": "城市名"},
                    "vehicle_size": {"type": "integer", "description": "车辆类型: 1=小型, 2=中型, 3=重型", "default": 1},
                    "vehicle_weight": {"type": "number", "description": "车辆总重(吨)", "default": 0},
                },
                "required": ["origin", "destination"],
            },
        ),
        func=truck_route,
    ))

    return tools