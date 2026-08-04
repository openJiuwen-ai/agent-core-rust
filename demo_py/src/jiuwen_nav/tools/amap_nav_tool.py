"""
高德地图驾车路线规划工具 (legacy wrapper).

This file provides the original amap_navigation tool for backward compatibility.
New tools use amap_client.py for shared HTTP access and geocode_address().

The driving_route tool in route_tool.py supersedes this with waypoints support,
but this wrapper remains for existing A2A/sa integrations that call amap_navigation.
"""

import logging

from openjiuwen.core.foundation.tool.base import ToolCard
from openjiuwen.core.foundation.tool.function.function import LocalFunction

from .route_tool import driving_route

logger = logging.getLogger(__name__)


def create_amap_nav_tool(amap_key: str = "") -> LocalFunction:
    """创建高德驾车路径规划工具（兼容旧接口）。

    Internally delegates to driving_route() from route_tool.py.
    """
    card = ToolCard(
        id="amap_nav_tool",
        name="amap_navigation",
        description="高德地图驾车路径规划。给定起点和终点地名，返回详细驾车路线（距离、时长、途经道路、转弯指示）。适用于导航、路线查询、出行规划等场景。",
        input_params={
            "type": "object",
            "properties": {
                "origin": {
                    "type": "string",
                    "description": "起点地名，如'天安门'、'北京西站'"
                },
                "destination": {
                    "type": "string",
                    "description": "终点地名，如'颐和园'、'上海虹桥机场'"
                },
                "city": {
                    "type": "string",
                    "description": "城市名，提高地名解析精度，如'北京'、'上海'"
                },
                "strategy": {
                    "type": "string",
                    "description": "路径策略: 最快/避免收费/最短距离/避免拥堵最快/综合推荐",
                    "default": "综合推荐"
                },
            },
            "required": ["origin", "destination"],
        },
    )

    return LocalFunction(card=card, func=driving_route)