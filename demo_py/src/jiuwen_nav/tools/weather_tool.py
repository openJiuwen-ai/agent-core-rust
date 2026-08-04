"""
出行辅助工具 — weather, traffic_status.

Weather: real-time weather + 3-day forecast.
Traffic: road congestion status.
"""

import json
import logging


from openjiuwen.core.foundation.tool.base import ToolCard
from openjiuwen.core.foundation.tool.function.function import LocalFunction

from .amap_client import amap_get, amap_error_result

logger = logging.getLogger(__name__)


# ─── weather ────────────────────────────────────────────────

def weather(city: str) -> str:
    """天气查询 — 实时气温、风力、雨雪 + 未来3天预报。"""
    params = {"city": city, "extensions": "all"}

    try:
        data = amap_get("v3/weather/weatherInfo", params)

        # Current weather
        lives = data.get("lives", [])
        current = {}
        if lives:
            live = lives[0]
            current = {
                "province": live.get("province", ""),
                "city": live.get("city", ""),
                "weather": live.get("weather", ""),
                "temperature": live.get("temperature", ""),
                "winddirection": live.get("winddirection", ""),
                "windpower": live.get("windpower", ""),
                "humidity": live.get("humidity", ""),
                "reporttime": live.get("reporttime", ""),
            }

        # 3-day forecast
        forecasts_raw = data.get("forecasts", [])
        forecasts = []
        if forecasts_raw:
            for fc in forecasts_raw:
                cast_list = fc.get("casts", [])
                for cast in cast_list:
                    forecasts.append({
                        "date": cast.get("date", ""),
                        "dayweather": cast.get("dayweather", ""),
                        "nightweather": cast.get("nightweather", ""),
                        "temphigh": cast.get("temphigh", ""),
                        "templow": cast.get("templow", ""),
                        "daywind": cast.get("daywind", ""),
                        "nightwind": cast.get("nightwind", ""),
                    })

        result = {
            "current": current,
            "forecasts": forecasts,
        }
        return json.dumps(result, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("weather", e)


# ─── traffic_status ────────────────────────────────────────

def traffic_status(city: str, road_name: str = "") -> str:
    """路况查询 — 主干道、高速拥堵状态和红绿黄拥堵等级。"""
    params = {"level": 5}
    if road_name:
        # Road-specific query
        params["city"] = city
        params["name"] = road_name
        endpoint = "v3/traffic/status/road"
    else:
        # City overview — use circle query around city center
        # First get city adcode from district
        params["city"] = city
        endpoint = "v3/traffic/status/road"

    try:
        data = amap_get(endpoint, params)
        roads = data.get("traffic", {}).get("evaluation", {})

        # Parse road-level data if available
        road_list = []
        traffic_info = data.get("traffic", {})

        evaluation = traffic_info.get("evaluation", {})
        result = {
            "city": city,
            "evaluation": {
                "expedite": evaluation.get("expedite", ""),
                "congested": evaluation.get("congested", ""),
                "blocked": evaluation.get("blocked", ""),
                "description": evaluation.get("description", ""),
            },
            "roads": road_list,
        }
        return json.dumps(result, ensure_ascii=False)
    except Exception as e:
        return amap_error_result("traffic_status", e)


# ─── Factory ──────────────────────────────────────────────────────

def create_weather_tools() -> list[LocalFunction]:
    """Create 2 weather/traffic LocalFunction tools."""
    tools = []

    tools.append(LocalFunction(
        card=ToolCard(
            id="weather",
            name="weather",
            description="天气查询：查询城市实时气温、风力、雨雪状态及未来3天预报。Agent可联动路线规划：下雨建议切换慢速路线、提醒带雨具。",
            input_params={
                "type": "object",
                "properties": {
                    "city": {"type": "string", "description": "城市名或adcode，如'西安'、'010'"},
                },
                "required": ["city"],
            },
        ),
        func=weather,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="traffic_status",
            name="traffic_status",
            description="交通路况查询：查询城市主干道、高速的拥堵状态（畅通/缓行/拥堵/严重拥堵）。Agent可动态重规划路线避开堵点。",
            input_params={
                "type": "object",
                "properties": {
                    "city": {"type": "string", "description": "城市名，如'西安'"},
                    "road_name": {"type": "string", "description": "指定道路名（可选），如'长安路'"},
                },
                "required": ["city"],
            },
        ),
        func=traffic_status,
    ))

    return tools