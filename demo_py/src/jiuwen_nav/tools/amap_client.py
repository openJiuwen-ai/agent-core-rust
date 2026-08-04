"""
Amap shared HTTP client and utility functions.

All nav tools use amap_get() for unified API calls:
- Auto-injects API key from config
- Consistent error handling and JSON return format
- Common format helpers for distance/time/location
"""

import json
import logging
import math

import httpx

logger = logging.getLogger(__name__)

AMAP_BASE = "https://restapi.amap.com"


def get_amap_key() -> str:
    """Lazy-load amap key from config (avoids circular import)."""
    from src.config import get_config
    key = get_config().amap_api_key
    if not key:
        raise ValueError("高德 API Key 未配置，请在 ~/.jiuwen_agents/config.yaml 中设置 amap.api_key")
    return key


def amap_get(endpoint: str, params: dict, timeout: int = 15) -> dict:
    """Call Amap Web API with auto-injected key.

    Args:
        endpoint: API path like "v3/geocode/geo"
        params: Query parameters (key will be added automatically)
        timeout: Request timeout in seconds

    Returns:
        Parsed JSON dict from Amap response

    Raises:
        ValueError: If API key missing
        httpx.HTTPError: If request fails
    """
    key = get_amap_key()
    full_params = {"key": key, "output": "JSON", **params}

    url = f"{AMAP_BASE}/{endpoint}"
    try:
        resp = httpx.get(url, params=full_params, timeout=timeout)
        data = resp.json()
    except httpx.HTTPError as e:
        logger.error(f"Amap request error: {endpoint} - {e}")
        raise
    except Exception as e:
        logger.error(f"Amap parse error: {endpoint} - {e}")
        raise

    status = data.get("status")
    if status != "1":
        info = data.get("info", "未知错误")
        infocode = data.get("infocode", "")
        logger.warning(f"Amap API error: {endpoint} - status={status}, info={info}, infocode={infocode}")
        raise ValueError(f"高德API错误: {info} (infocode: {infocode})")

    return data


def amap_error_result(tool_name: str, error: Exception) -> str:
    """Format error as JSON string for tool return."""
    msg = str(error)
    if "未配置" in msg:
        return json.dumps({"error": msg}, ensure_ascii=False)
    return json.dumps({"error": f"{tool_name}调用失败: {msg}"}, ensure_ascii=False)


# ─── Format helpers ────────────────────────────────────────────

def format_distance(meters: int | float) -> str:
    """Format meters to human-readable string."""
    if meters < 1000:
        return f"{int(meters)}米"
    return f"{meters / 1000:.1f}公里"


def format_duration(seconds: int) -> str:
    """Format seconds to human-readable duration."""
    if seconds <= 0:
        return "0分钟"
    hours = seconds // 3600
    mins = (seconds % 3600) // 60
    if hours > 0:
        return f"{hours}小时{mins}分钟"
    return f"{mins}分钟"


def geocode_address(address: str, city: str = "") -> str | None:
    """Geocode address to location string "lng,lat". Returns None on failure."""
    params = {"address": address}
    if city:
        params["city"] = city

    try:
        data = amap_get("v3/geocode/geo", params)
        geocodes = data.get("geocodes", [])
        if geocodes:
            return geocodes[0].get("location", "")
    except Exception as e:
        logger.warning(f"Geocode failed for '{address}': {e}")
    return None


def haversine_distance(lng1: float, lat1: float, lng2: float, lat2: float) -> float:
    """Calculate straight-line distance between two points in km (Haversine formula)."""
    R = 6371.0  # Earth radius in km
    dlat = math.radians(lat2 - lat1)
    dlng = math.radians(lng2 - lng1)
    a = math.sin(dlat / 2) ** 2 + math.cos(math.radians(lat1)) * math.cos(math.radians(lat2)) * math.sin(dlng / 2) ** 2
    c = 2 * math.asin(math.sqrt(a))
    return R * c


def parse_location(loc: str) -> tuple[float, float] | None:
    """Parse "lng,lat" string to (lng, lat) tuple."""
    try:
        parts = loc.split(",")
        if len(parts) == 2:
            return float(parts[0]), float(parts[1])
    except (ValueError, TypeError):
        pass
    return None