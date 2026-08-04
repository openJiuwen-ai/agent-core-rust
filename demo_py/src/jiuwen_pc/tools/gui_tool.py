"""
GUI control tools for jiuwen_pc — mouse, keyboard, screen operations.

Uses pyautogui for mouse/keyboard, mss for screenshots, PaddleOCR for OCR.
All tools are LocalFunction (sync call, simple string return).
"""

import base64
import io
import json
import logging
import tempfile
from pathlib import Path
from typing import Any


import pyautogui
import mss
import mss.tools
from PIL import Image

from openjiuwen.core.foundation.tool.base import ToolCard
from openjiuwen.core.foundation.tool.function.function import LocalFunction

logger = logging.getLogger(__name__)

# pyautogui safety: pause between actions, failsafe corner abort
pyautogui.PAUSE = 0.1
pyautogui.FAILSAFE = True

# PaddleOCR lazy singleton — init takes 3-5s, only on first OCR call
_ocr_engine = None


def _get_ocr_engine(lang: str = "ch"):
    global _ocr_engine
    if _ocr_engine is None:
        from paddleocr import PaddleOCR
        logger.info("Initializing PaddleOCR engine (first call, ~3-5s)")
        _ocr_engine = PaddleOCR(use_angle_cls=True, lang=lang, show_log=False)
    return _ocr_engine


def _parse_region(region: str | None) -> dict | None:
    """Parse 'x,y,w,h' region string to mss-compatible dict."""
    if not region:
        return None
    try:
        parts = [int(p.strip()) for p in region.split(",")]
        if len(parts) != 4:
            return None
        x, y, w, h = parts
        return {"left": x, "top": y, "width": w, "height": h}
    except (ValueError, TypeError):
        return None


# ─── Mouse ────────────────────────────────────────────────────

def mouse_move(x: int, y: int) -> str:
    pyautogui.moveTo(x, y)
    return f"Mouse moved to ({x}, {y})"


def mouse_click(x: int = None, y: int = None, button: str = "left", clicks: int = 1) -> str:
    if x is not None and y is not None:
        pyautogui.click(x=x, y=y, button=button, clicks=clicks)
        click_type = "Double-clicked" if clicks == 2 else "Clicked"
        return f"{click_type} {button} at ({x}, {y})"
    else:
        pyautogui.click(button=button, clicks=clicks)
        pos = pyautogui.position()
        click_type = "Double-clicked" if clicks == 2 else "Clicked"
        return f"{click_type} {button} at current position ({pos.x}, {pos.y})"


def mouse_drag(start_x: int, start_y: int, end_x: int, end_y: int, duration: float = 0.5) -> str:
    pyautogui.moveTo(start_x, start_y)
    pyautogui.drag(
        end_x - start_x, end_y - start_y,
        duration=duration, button="left",
    )
    return f"Dragged from ({start_x}, {start_y}) to ({end_x}, {end_y})"


def mouse_scroll(dx: int = 0, dy: int = 0) -> str:
    if dy != 0:
        pyautogui.scroll(dy)
    if dx != 0:
        pyautogui.hscroll(dx)
    return f"Scrolled dx={dx}, dy={dy}"


# ─── Keyboard ─────────────────────────────────────────────────

def key_type(text: str, interval: float = 0.02) -> str:
    pyautogui.typewrite(text, interval=interval)
    return f"Typed: '{text}'"


def key_press(keys: str) -> str:
    """Press hotkey combo like 'ctrl+c', 'alt+tab'."""
    key_list = [k.strip() for k in keys.split("+")]
    pyautogui.hotkey(*key_list)
    return f"Pressed hotkey: {keys}"


def key_tap(key: str) -> str:
    pyautogui.press(key)
    return f"Tapped key: {key}"


# ─── Screen ───────────────────────────────────────────────────

def screen_capture(region: str = None) -> str:
    """Take screenshot, save to /tmp, return JSON with path + base64."""
    with mss.mss() as sct:
        monitor = sct.monitors[1]  # primary monitor
        region_dict = _parse_region(region)
        if region_dict:
            monitor = region_dict

        screenshot = sct.grab(monitor)
        img = Image.frombytes("RGB", screenshot.size, screenshot.bgra, "raw", "bgrx")

        # Save to temp file
        tmp_path = tempfile.mktemp(suffix=".png", prefix="screenshot_")
        img.save(tmp_path, "PNG")

        # Base64 encode (limit size: resize if >500KB raw)
        buf = io.BytesIO()
        img.save(buf, format="PNG")
        raw_size = buf.tell()
        if raw_size > 500_000:
            scale = 0.5
            resized = img.resize(
                (int(img.width * scale), int(img.height * scale)),
                Image.Resampling.LANCZOS,
            )
            buf = io.BytesIO()
            resized.save(buf, format="PNG")

        b64 = base64.b64encode(buf.getvalue()).decode("ascii")

        result = {
            "width": img.width,
            "height": img.height,
            "path": tmp_path,
            "image_base64": b64,
        }
        return json.dumps(result, ensure_ascii=False)


def screen_ocr(region: str = None, language: str = "ch") -> str:
    """OCR on screenshot region, return text + block positions."""
    # Capture first
    with mss.mss() as sct:
        monitor = sct.monitors[1]
        region_dict = _parse_region(region)
        if region_dict:
            monitor = region_dict

        screenshot = sct.grab(monitor)
        img = Image.frombytes("RGB", screenshot.size, screenshot.bgra, "raw", "bgrx")

    # Save to temp for PaddleOCR (it needs a file path or numpy array)
    tmp_path = tempfile.mktemp(suffix=".png", prefix="ocr_")
    img.save(tmp_path, "PNG")

    ocr = _get_ocr_engine(language)
    results = ocr.ocr(tmp_path, cls=True)

    # Parse results
    all_text = []
    blocks = []
    if results and results[0]:
        for line in results[0]:
            bbox_points = line[0]  # [[x1,y1],[x2,y2],[x3,y3],[x4,y4]]
            text = line[1][0]
            confidence = line[1][1]

            # Convert 4-point bbox to x,y,w,h
            xs = [p[0] for p in bbox_points]
            ys = [p[1] for p in bbox_points]
            x = int(min(xs))
            y = int(min(ys))
            w = int(max(xs) - x)
            h = int(max(ys) - y)

            all_text.append(text)
            blocks.append({
                "text": text,
                "bbox": [x, y, w, h],
                "confidence": round(confidence, 3),
            })

    result = {
        "text": "\n".join(all_text),
        "blocks": blocks,
    }
    return json.dumps(result, ensure_ascii=False)


def screen_info() -> str:
    """Return screen resolution and current mouse position."""
    with mss.mss() as sct:
        monitor = sct.monitors[1]
        width = monitor["width"]
        height = monitor["height"]

    pos = pyautogui.position()
    result = {
        "resolution": {"width": width, "height": height},
        "mouse_position": {"x": pos.x, "y": pos.y},
    }
    return json.dumps(result, ensure_ascii=False)


# ─── Factory ──────────────────────────────────────────────────

def create_gui_tools() -> list[LocalFunction]:
    """Create 10 GUI control LocalFunction tools."""

    tools = []

    # Mouse tools
    tools.append(LocalFunction(
        card=ToolCard(
            id="mouse_move",
            name="mouse_move",
            description="移动鼠标到指定坐标位置",
            input_params={
                "type": "object",
                "properties": {
                    "x": {"type": "integer", "description": "目标 X 坐标"},
                    "y": {"type": "integer", "description": "目标 Y 坐标"},
                },
                "required": ["x", "y"],
            },
        ),
        func=mouse_move,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="mouse_click",
            name="mouse_click",
            description="鼠标点击（左键/右键/中键，单击/双击）。可指定坐标或在当前位置点击。",
            input_params={
                "type": "object",
                "properties": {
                    "x": {"type": "integer", "description": "点击位置 X 坐标，省略则在当前位置点击"},
                    "y": {"type": "integer", "description": "点击位置 Y 坐标，省略则在当前位置点击"},
                    "button": {
                        "type": "string",
                        "description": "鼠标按键: left/right/middle",
                        "enum": ["left", "right", "middle"],
                        "default": "left",
                    },
                    "clicks": {
                        "type": "integer",
                        "description": "点击次数: 1=单击, 2=双击",
                        "default": 1,
                    },
                },
                "required": [],
            },
        ),
        func=mouse_click,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="mouse_drag",
            name="mouse_drag",
            description="鼠标拖拽操作：从起点拖拽到终点",
            input_params={
                "type": "object",
                "properties": {
                    "start_x": {"type": "integer", "description": "起点 X 坐标"},
                    "start_y": {"type": "integer", "description": "起点 Y 坐标"},
                    "end_x": {"type": "integer", "description": "终点 X 坐标"},
                    "end_y": {"type": "integer", "description": "终点 Y 坐标"},
                    "duration": {
                        "type": "number",
                        "description": "拖拽持续时间（秒），默认 0.5",
                        "default": 0.5,
                    },
                },
                "required": ["start_x", "start_y", "end_x", "end_y"],
            },
        ),
        func=mouse_drag,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="mouse_scroll",
            name="mouse_scroll",
            description="鼠标滚轮滚动。dy 正值向上滚，负值向下滚；dx 正值向右滚，负值向左滚。",
            input_params={
                "type": "object",
                "properties": {
                    "dx": {
                        "type": "integer",
                        "description": "水平滚动量，正值向右，负值向左",
                        "default": 0,
                    },
                    "dy": {
                        "type": "integer",
                        "description": "垂直滚动量，正值向上，负值向下",
                        "default": 3,
                    },
                },
                "required": [],
            },
        ),
        func=mouse_scroll,
    ))

    # Keyboard tools
    tools.append(LocalFunction(
        card=ToolCard(
            id="key_type",
            name="key_type",
            description="输入文本字符串。用于在输入框、文本编辑器中输入内容。",
            input_params={
                "type": "object",
                "properties": {
                    "text": {"type": "string", "description": "要输入的文本内容"},
                    "interval": {
                        "type": "number",
                        "description": "每个字符输入间隔（秒），默认 0.02",
                        "default": 0.02,
                    },
                },
                "required": ["text"],
            },
        ),
        func=key_type,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="key_press",
            name="key_press",
            description="按下快捷键/组合键。用 + 号连接组合键，如 'ctrl+c', 'alt+tab', 'ctrl+shift+s'。",
            input_params={
                "type": "object",
                "properties": {
                    "keys": {
                        "type": "string",
                        "description": "组合键，用 + 号连接，如 'ctrl+c', 'alt+tab', 'ctrl+s'",
                    },
                },
                "required": ["keys"],
            },
        ),
        func=key_press,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="key_tap",
            name="key_tap",
            description="按下并释放单个按键，如 enter、esc、space、tab、backspace、delete 等。",
            input_params={
                "type": "object",
                "properties": {
                    "key": {
                        "type": "string",
                        "description": "按键名称，如 'enter', 'esc', 'space', 'tab', 'backspace'",
                    },
                },
                "required": ["key"],
            },
        ),
        func=key_tap,
    ))

    # Screen tools
    tools.append(LocalFunction(
        card=ToolCard(
            id="screen_capture",
            name="screen_capture",
            description="截取屏幕截图。支持全屏截图和区域截图。返回 JSON 含图片路径和 base64 编码。",
            input_params={
                "type": "object",
                "properties": {
                    "region": {
                        "type": "string",
                        "description": "截图区域，格式 'x,y,w,h'。省略则为全屏截图。",
                    },
                },
                "required": [],
            },
        ),
        func=screen_capture,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="screen_ocr",
            name="screen_ocr",
            description="截屏并 OCR 识别文字。返回识别的文字内容和每个文字块的坐标位置。适用于识别按钮文字、弹窗内容、输入框标签等。",
            input_params={
                "type": "object",
                "properties": {
                    "region": {
                        "type": "string",
                        "description": "OCR 区域，格式 'x,y,w,h'。省略则为全屏。",
                    },
                    "language": {
                        "type": "string",
                        "description": "OCR 语言: ch=中英混合, en=英文",
                        "enum": ["ch", "en"],
                        "default": "ch",
                    },
                },
                "required": [],
            },
        ),
        func=screen_ocr,
    ))

    tools.append(LocalFunction(
        card=ToolCard(
            id="screen_info",
            name="screen_info",
            description="获取屏幕分辨率和鼠标当前位置。",
            input_params={
                "type": "object",
                "properties": {},
                "required": [],
            },
        ),
        func=screen_info,
    ))

    return tools