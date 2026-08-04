"""Session persistence store for Jiuwen Agents.

Saves/loads session data (messages + stream chunks) as JSON files
under ~/.jiuwen_agents/sessions/.
"""

import json
import logging
from datetime import datetime
from pathlib import Path
from typing import Dict, List, Optional

logger = logging.getLogger(__name__)

SESSIONS_DIR = Path.home() / ".jiuwen_agents" / "sessions"


class SessionStore:
    """File-based session data store."""

    def __init__(self):
        SESSIONS_DIR.mkdir(parents=True, exist_ok=True)

    def _path(self, session_id: str) -> Path:
        return SESSIONS_DIR / f"{session_id}.json"

    def save(self, session_id: str, data: Dict) -> None:
        """Save session data to JSON file."""
        path = self._path(session_id)
        # Ensure updated_at is set
        if "updated_at" not in data:
            data["updated_at"] = datetime.now().isoformat()
        if "session_id" not in data:
            data["session_id"] = session_id
        with open(path, "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, indent=2)
        logger.debug(f"Saved session {session_id}")

    def load(self, session_id: str) -> Optional[Dict]:
        """Load session data from JSON file. Returns None if not found."""
        path = self._path(session_id)
        if not path.exists():
            return None
        try:
            with open(path, encoding="utf-8") as f:
                return json.load(f)
        except (json.JSONDecodeError, OSError) as e:
            logger.warning(f"Failed to load session {session_id}: {e}")
            return None

    def delete(self, session_id: str) -> bool:
        """Delete session file. Returns True if file existed and was deleted."""
        path = self._path(session_id)
        if path.exists():
            path.unlink()
            logger.debug(f"Deleted session {session_id}")
            return True
        return False

    def list_sessions(self, agent_type: Optional[str] = None) -> List[Dict]:
        """List all sessions, optionally filtered by agent_type.

        Returns list of dicts with session_id, agent_type, created_at,
        updated_at, message_count.
        """
        sessions = []
        for path in SESSIONS_DIR.glob("*.json"):
            try:
                with open(path, encoding="utf-8") as f:
                    data = json.load(f)
                entry = {
                    "session_id": data.get("session_id", path.stem),
                    "agent_type": data.get("agent_type", "unknown"),
                    "created_at": data.get("created_at", ""),
                    "updated_at": data.get("updated_at", ""),
                    "message_count": data.get("message_count", 0),
                }
                if agent_type and entry["agent_type"] != agent_type:
                    continue
                sessions.append(entry)
            except (json.JSONDecodeError, OSError) as e:
                logger.warning(f"Skipping corrupt session file {path}: {e}")
        # Sort by updated_at descending (most recent first)
        sessions.sort(key=lambda s: s.get("updated_at", ""), reverse=True)
        return sessions