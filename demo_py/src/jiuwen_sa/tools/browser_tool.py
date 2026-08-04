"""
Browser tools for openjiuwen - wraps hupii_agent browser_tool.

Provides web browsing capability for ReActAgent.
"""

import json
import subprocess
import sys
import logging
from pathlib import Path
from typing import Dict, Any

# Import openjiuwen tool classes

from src.jiuwen_sa._core import ToolCard, LocalFunction

logger = logging.getLogger(__name__)

BROWSER_SCRIPT = Path(__file__).parent.parent.parent / "tools" / "browser_script.py"


def browser_search(query: str) -> str:
    """
    Search on Bing and return page content.

    Args:
        query: Search query

    Returns:
        Search results content
    """
    search_url = f"https://www.bing.com/search?q={query}"
    return _run_browser(search_url)


def browser_navigate(url: str) -> str:
    """
    Navigate to URL and get page content.

    Args:
        url: URL to navigate

    Returns:
        Page content
    """
    return _run_browser(url)


def _run_browser(url: str) -> str:
    """Run browser script in subprocess."""
    try:
        result = subprocess.run(
            [sys.executable, str(BROWSER_SCRIPT), url],
            capture_output=True,
            text=True,
            timeout=60
        )

        if result.returncode != 0:
            return f"Error: {result.stderr.strip() or 'Unknown browser error'}"

        output = result.stdout.strip()
        if output:
            data = json.loads(output)
            if data.get("success"):
                content = data.get("content", "")
                # Truncate if too long
                if len(content) > 2000:
                    content = content[:2000] + "... (truncated)"
                return content
            else:
                return f"Error: {data.get('error', 'Unknown error')}"
        return "Error: No output from browser"

    except subprocess.TimeoutExpired:
        return "Error: Browser operation timed out"
    except json.JSONDecodeError:
        return "Error: Invalid browser output"
    except Exception as e:
        return f"Error: {str(e)}"


def create_browser_tools() -> list:
    """
    Create browser tools for openjiuwen ReActAgent.

    Returns:
        List of LocalFunction tool instances
    """
    # Search tool
    search_card = ToolCard(
        id="browser_search_tool",
        name="browser_search",
        description="Search for information on Bing. Returns page content with search results.",
        input_params={
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "description": "Search query"
                }
            },
            "required": ["query"]
        }
    )

    # Navigate tool
    navigate_card = ToolCard(
        id="browser_navigate_tool",
        name="browser_navigate",
        description="Navigate to a specific URL and get page content.",
        input_params={
            "type": "object",
            "properties": {
                "url": {
                    "type": "string",
                    "description": "The URL to navigate to"
                }
            },
            "required": ["url"]
        }
    )

    return [
        LocalFunction(card=search_card, func=browser_search),
        LocalFunction(card=navigate_card, func=browser_navigate),
    ]