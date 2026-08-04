"""
Tools for JiuwenNavAgent — navigation and map tools.

Exports:
- create_amap_nav_tool: original driving route tool (backward compat)
- create_all_nav_tools: all 16 nav tools across 7 groups (local mode)
- create_amap_mcp_tools: tools from 高德官方 MCP SSE server (mcp_sse mode)
"""

from .amap_nav_tool import create_amap_nav_tool
from .geocode_tool import create_geocode_tools
from .route_tool import create_route_tools
from .distance_tool import create_distance_tools
from .district_tool import create_district_tools
from .poi_tool import create_poi_tools
from .weather_tool import create_weather_tools
from .amap_mcp_tool import create_amap_mcp_tools


def create_all_nav_tools(amap_key: str = "") -> list:
    """Create all 16 navigation LocalFunction tools across 7 groups.

    Args:
        amap_key: Amap API key (optional, will load from config if empty)

    Returns:
        List of 16 LocalFunction tools
    """
    tools = []

    # Group 1: 地址解析 (3 tools)
    tools.extend(create_geocode_tools())

    # Group 2: 路线导航 (5 tools) — driving_route replaces old amap_navigation
    tools.extend(create_route_tools())

    # Group 3: 距离测算 (2 tools)
    tools.extend(create_distance_tools())

    # Group 4: 行政区域 (1 tool)
    tools.extend(create_district_tools())

    # Group 5: POI搜索 (3 tools)
    tools.extend(create_poi_tools())

    # Group 6: 出行辅助 (2 tools)
    tools.extend(create_weather_tools())

    return tools


__all__ = ["create_amap_nav_tool", "create_all_nav_tools", "create_amap_mcp_tools"]