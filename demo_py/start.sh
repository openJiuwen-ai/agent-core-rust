#!/bin/bash
# Jiuwen Agents Web App Startup Script (Dev Mode)
# Starts A2A servers (nav, pc), FastAPI backend, and Vite frontend
# Logs are written to ~/.jiuwen_agents/logs/

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
LOG_DIR="$HOME/.jiuwen_agents/logs"
LOG_FILE="$LOG_DIR/jiuwen_agents.log"
WEBUI_DIR="$SCRIPT_DIR/src/web/webui"
PID_DIR="$HOME/.jiuwen_agents/pids"

# Create directories
mkdir -p "$LOG_DIR" "$PID_DIR"

TIMESTAMP=$(date '+%Y-%m-%d %H:%M:%S')

echo "[$TIMESTAMP] Starting Jiuwen Agents Web App..." | tee -a "$LOG_FILE"

# Ensure ~/.jiuwen_agents/ + config.yaml exist; on first run a sanitized
# example config is written. We import src.config (PYTHONPATH=SCRIPT_DIR) so
# the same init path runs whether you use start.sh or a direct `python -m`.
CONFIG_INIT=$(PYTHONPATH="$SCRIPT_DIR" python -c "from src.config import ensure_workdir_initialized; print('1' if ensure_workdir_initialized() else '0')" 2>/dev/null || echo "0")
if [ "$CONFIG_INIT" = "1" ]; then
    cat <<'EOF' | tee -a "$LOG_FILE"

╔════════════════════════════════════════════════════════════════════════╗
║  First-run setup: wrote an example config to                       ║
║      ~/.jiuwen_agents/config.yaml                                    ║
║                                                                      ║
║  Edit it and fill in the YOUR_* placeholders before the agents work: ║
║    • api_key            (YOUR_DEEPSEEK_API_KEY)  — LLM provider      ║
║    • amap.api_key       (YOUR_AMAP_API_KEY)     — jiuwen_nav maps    ║
║    • mcp.servers.tavily env TAVILY_API_KEY      — web search         ║
║    • agent_core_backend: rust | python           — SA kernel         ║
║    • mcp.sa/pc/nav.servers                        — MCP tool set      ║
║                                                                      ║
║  All config is read from this file — edit it directly (env-var        ║
║  overrides were removed).                                             ║
╚════════════════════════════════════════════════════════════════════════╝

EOF
fi

# Install Python dependencies if needed (pyproject.toml is the single source
# of truth). Probe a representative subset; if anything is missing, install
# the whole project. PaddleOCR ([ocr] extra) is heavy and lazy-loaded by
# jiuwen_pc's screen_ocr — install on demand:  pip install .[ocr]
# NOTE: neither `openjiuwen` (pure-python core) nor the python `mcp` SDK nor
# the python `a2a-sdk` is probed here — under the rust backend all three are
# unused (rust core via `openjiuwenrust` + PyMcpClient + LfA2aClient/A2aServer).
# They're optional dependencies (`pip install .[python-core]`), only needed
# for the python kernel backend. Probing them here would pull them back in via
# the install. Probe `openjiuwenrust` instead — that's what the rust backend
# actually needs.
python -c "import openjiuwenrust, fastapi, uvicorn" 2>/dev/null
if [ $? -ne 0 ]; then
    echo "[$TIMESTAMP] Installing Python dependencies (pip install .)..." | tee -a "$LOG_FILE"
    pip install . -q | tee -a "$LOG_FILE"
fi

# Start jiuwen_nav A2A server (port 8001)
if [ -f "$PID_DIR/nav.pid" ] && kill -0 "$(cat $PID_DIR/nav.pid)" 2>/dev/null; then
    echo "[$TIMESTAMP] jiuwen_nav A2A server already running (PID $(cat $PID_DIR/nav.pid))" | tee -a "$LOG_FILE"
else
    echo "[$TIMESTAMP] Starting jiuwen_nav A2A server on port 8001..." | tee -a "$LOG_FILE"
    cd "$SCRIPT_DIR"
    python -m src.jiuwen_nav.a2a_server >> "$LOG_DIR/nav.log" 2>&1 &
    NAV_PID=$!
    echo "$NAV_PID" > "$PID_DIR/nav.pid"
    echo "[$TIMESTAMP] Nav PID: $NAV_PID" | tee -a "$LOG_FILE"
fi

# Start jiuwen_pc A2A server (port 8002)
if [ -f "$PID_DIR/pc.pid" ] && kill -0 "$(cat $PID_DIR/pc.pid)" 2>/dev/null; then
    echo "[$TIMESTAMP] jiuwen_pc A2A server already running (PID $(cat $PID_DIR/pc.pid))" | tee -a "$LOG_FILE"
else
    echo "[$TIMESTAMP] Starting jiuwen_pc A2A server on port 8002..." | tee -a "$LOG_FILE"
    cd "$SCRIPT_DIR"
    python -m src.jiuwen_pc.a2a_server >> "$LOG_DIR/pc.log" 2>&1 &
    PC_PID=$!
    echo "$PC_PID" > "$PID_DIR/pc.pid"
    echo "[$TIMESTAMP] jiuwen_pc PID: $PC_PID" | tee -a "$LOG_FILE"
fi

# Start jiuwen_sa standalone HTTP service (port 8768) - rust/python core SA agent.
# The backend calls it via SSE /stream. Core backend is config-driven
# (agent_core_backend in config.yaml).
if [ -f "$PID_DIR/sa.pid" ] && kill -0 "$(cat $PID_DIR/sa.pid)" 2>/dev/null; then
    echo "[$TIMESTAMP] jiuwen_sa already running (PID $(cat $PID_DIR/sa.pid))" | tee -a "$LOG_FILE"
else
    echo "[$TIMESTAMP] Starting jiuwen_sa on port 8768..." | tee -a "$LOG_FILE"
    cd "$SCRIPT_DIR"
    python -m src.jiuwen_sa.server >> "$LOG_DIR/sa.log" 2>&1 &
    SA_PID=$!
    echo "$SA_PID" > "$PID_DIR/sa.pid"
    echo "[$TIMESTAMP] sa PID: $SA_PID" | tee -a "$LOG_FILE"
fi

# Check if backend already running
if [ -f "$PID_DIR/backend.pid" ] && kill -0 "$(cat $PID_DIR/backend.pid)" 2>/dev/null; then
    echo "[$TIMESTAMP] Backend already running (PID $(cat $PID_DIR/backend.pid))" | tee -a "$LOG_FILE"
else
    # Start FastAPI backend on internal port 18765 (hardcoded in src/web/app.py;
    # must match vite.config.ts BACKEND_PORT — not user-tunable).
    echo "[$TIMESTAMP] Starting backend on port 18765..." | tee -a "$LOG_FILE"
    cd "$SCRIPT_DIR"
    python -m src.web.app >> "$LOG_DIR/backend.log" 2>&1 &
    BACKEND_PID=$!
    echo "$BACKEND_PID" > "$PID_DIR/backend.pid"
    echo "[$TIMESTAMP] Backend PID: $BACKEND_PID" | tee -a "$LOG_FILE"
fi

# Install npm dependencies if needed
if [ ! -d "$WEBUI_DIR/node_modules" ]; then
    echo "[$TIMESTAMP] Installing frontend dependencies..." | tee -a "$LOG_FILE"
    cd "$WEBUI_DIR" && npm install >> "$LOG_DIR/frontend.log" 2>&1
fi

# Start Vite frontend on port 8765 (proxies to backend)
if [ -f "$PID_DIR/frontend.pid" ] && kill -0 "$(cat $PID_DIR/frontend.pid)" 2>/dev/null; then
    echo "[$TIMESTAMP] Frontend already running (PID $(cat $PID_DIR/frontend.pid))" | tee -a "$LOG_FILE"
else
    echo "[$TIMESTAMP] Starting frontend on port 8765..." | tee -a "$LOG_FILE"
    cd "$WEBUI_DIR"
    npm run dev >> "$LOG_DIR/frontend.log" 2>&1 &
    FRONTEND_PID=$!
    echo "$FRONTEND_PID" > "$PID_DIR/frontend.pid"
    echo "[$TIMESTAMP] Frontend PID: $FRONTEND_PID" | tee -a "$LOG_FILE"
fi

# Wait for services to be ready
echo "[$TIMESTAMP] Waiting for services to start..." | tee -a "$LOG_FILE"
sleep 5

# Check health
BACKEND_HEALTH=$(curl -s http://127.0.0.1:18765/health 2>/dev/null)
NAV_CARD=$(curl -s http://127.0.0.1:8001/.well-known/agent-card.json 2>/dev/null | head -1)
PC_CARD=$(curl -s http://127.0.0.1:8002/.well-known/agent-card.json 2>/dev/null | head -1)
SA_HEALTH=$(curl -s http://127.0.0.1:8768/health 2>/dev/null)
FRONTEND_READY=$(curl -s http://127.0.0.1:8765/ 2>/dev/null | head -1)

if [ -n "$BACKEND_HEALTH" ]; then
    echo "[$TIMESTAMP] Backend: OK" | tee -a "$LOG_FILE"
else
    echo "[$TIMESTAMP] Backend: Starting..." | tee -a "$LOG_FILE"
fi

if [ -n "$NAV_CARD" ]; then
    echo "[$TIMESTAMP] jiuwen_nav A2A server: OK" | tee -a "$LOG_FILE"
else
    echo "[$TIMESTAMP] jiuwen_nav A2A server: Starting..." | tee -a "$LOG_FILE"
fi

if [ -n "$PC_CARD" ]; then
    echo "[$TIMESTAMP] jiuwen_pc A2A server: OK" | tee -a "$LOG_FILE"
else
    echo "[$TIMESTAMP] jiuwen_pc A2A server: Starting..." | tee -a "$LOG_FILE"
fi

if [ -n "$SA_HEALTH" ]; then
    echo "[$TIMESTAMP] jiuwen_sa (python): OK" | tee -a "$LOG_FILE"
else
    echo "[$TIMESTAMP] jiuwen_sa (python): Starting..." | tee -a "$LOG_FILE"
fi

if [ -n "$FRONTEND_READY" ]; then
    echo "[$TIMESTAMP] Frontend: OK" | tee -a "$LOG_FILE"
else
    echo "[$TIMESTAMP] Frontend: Starting..." | tee -a "$LOG_FILE"
fi

echo "[$TIMESTAMP] Access at http://localhost:8765" | tee -a "$LOG_FILE"
echo "[$TIMESTAMP] A2A nav: http://127.0.0.1:8001, pc: http://127.0.0.1:8002" | tee -a "$LOG_FILE"
echo "[$TIMESTAMP] jiuwen_sa (python): http://127.0.0.1:8768" | tee -a "$LOG_FILE"
echo "[$TIMESTAMP] Backend log: $LOG_DIR/backend.log" | tee -a "$LOG_FILE"
echo "[$TIMESTAMP] Frontend log: $LOG_DIR/frontend.log" | tee -a "$LOG_FILE"
echo "[$TIMESTAMP] sa log: $LOG_DIR/sa.log" | tee -a "$LOG_FILE"
echo "" | tee -a "$LOG_FILE"
echo "Press Ctrl+C to stop (or run: ./stop.sh)" | tee -a "$LOG_FILE"

# Keep script running - wait for any process to exit
while true; do
    if [ -f "$PID_DIR/nav.pid" ] && ! kill -0 "$(cat $PID_DIR/nav.pid)" 2>/dev/null; then
        echo "[$(date '+%Y-%m-%d %H:%M:%S')] Nav A2A server died" | tee -a "$LOG_FILE"
        break
    fi
    if [ -f "$PID_DIR/pc.pid" ] && ! kill -0 "$(cat $PID_DIR/pc.pid)" 2>/dev/null; then
        echo "[$(date '+%Y-%m-%d %H:%M:%S')] PC A2A server died" | tee -a "$LOG_FILE"
        break
    fi
    if [ -f "$PID_DIR/backend.pid" ] && ! kill -0 "$(cat $PID_DIR/backend.pid)" 2>/dev/null; then
        echo "[$(date '+%Y-%m-%d %H:%M:%S')] Backend process died" | tee -a "$LOG_FILE"
        break
    fi
    if [ -f "$PID_DIR/frontend.pid" ] && ! kill -0 "$(cat $PID_DIR/frontend.pid)" 2>/dev/null; then
        echo "[$(date '+%Y-%m-%d %H:%M:%S')] Frontend process died" | tee -a "$LOG_FILE"
        break
    fi
    sleep 5
done