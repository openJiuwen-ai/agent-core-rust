#!/bin/bash
# Jiuwen Agents Web App Stop Script
# Stops all services: A2A servers, frontend (Vite), and backend (FastAPI)

LOG_DIR="$HOME/.jiuwen_agents/logs"
LOG_FILE="$LOG_DIR/jiuwen_agents.log"
PID_DIR="$HOME/.jiuwen_agents/pids"

mkdir -p "$LOG_DIR" "$PID_DIR"

TIMESTAMP=$(date '+%Y-%m-%d %H:%M:%S')

echo "[$TIMESTAMP] Stopping Jiuwen Agents Web App..." | tee -a "$LOG_FILE"

# Stop jiuwen_nav A2A server (port 8001)
if [ -f "$PID_DIR/nav.pid" ]; then
    NAV_PID=$(cat "$PID_DIR/nav.pid")
    if kill -0 "$NAV_PID" 2>/dev/null; then
        echo "[$TIMESTAMP] Stopping jiuwen_nav A2A server (PID $NAV_PID)..." | tee -a "$LOG_FILE"
        kill "$NAV_PID" 2>/dev/null
    fi
    rm -f "$PID_DIR/nav.pid"
fi

# Also kill lingering jiuwen_nav processes on port 8001
NAV_PIDS=$(pgrep -f "jiuwen_nav.a2a_server" 2>/dev/null)
if [ -n "$NAV_PIDS" ]; then
    echo "[$TIMESTAMP] Killing jiuwen_nav A2A server (PIDs $NAV_PIDS)..." | tee -a "$LOG_FILE"
    kill $NAV_PIDS 2>/dev/null
fi

# Stop jiuwen_pc A2A server (port 8002)
if [ -f "$PID_DIR/pc.pid" ]; then
    PC_PID=$(cat "$PID_DIR/pc.pid")
    if kill -0 "$PC_PID" 2>/dev/null; then
        echo "[$TIMESTAMP] Stopping jiuwen_pc A2A server (PID $PC_PID)..." | tee -a "$LOG_FILE"
        kill "$PC_PID" 2>/dev/null
    fi
    rm -f "$PID_DIR/pc.pid"
fi

# Also kill lingering jiuwen_pc processes on port 8002
PC_PIDS=$(pgrep -f "jiuwen_pc.a2a_server" 2>/dev/null)
if [ -n "$PC_PIDS" ]; then
    echo "[$TIMESTAMP] Killing jiuwen_pc A2A server (PIDs $PC_PIDS)..." | tee -a "$LOG_FILE"
    kill $PC_PIDS 2>/dev/null
fi

# Stop jiuwen_sa standalone HTTP service (port 8768)
if [ -f "$PID_DIR/sa.pid" ]; then
    SA_PID=$(cat "$PID_DIR/sa.pid")
    if kill -0 "$SA_PID" 2>/dev/null; then
        echo "[$TIMESTAMP] Stopping jiuwen_sa service (PID $SA_PID)..." | tee -a "$LOG_FILE"
        kill "$SA_PID" 2>/dev/null
    fi
    rm -f "$PID_DIR/sa.pid"
fi

# Also kill any lingering jiuwen_sa.server processes
SA_PIDS=$(pgrep -f "python.*jiuwen_sa.server" 2>/dev/null)
if [ -n "$SA_PIDS" ]; then
    echo "[$TIMESTAMP] Killing jiuwen_sa service (PIDs $SA_PIDS)..." | tee -a "$LOG_FILE"
    kill $SA_PIDS 2>/dev/null
fi

# Stop backend (FastAPI on port 18765)
if [ -f "$PID_DIR/backend.pid" ]; then
    BACKEND_PID=$(cat "$PID_DIR/backend.pid")
    if kill -0 "$BACKEND_PID" 2>/dev/null; then
        echo "[$TIMESTAMP] Stopping jiuwen_agents backend (PID $BACKEND_PID)..." | tee -a "$LOG_FILE"
        kill "$BACKEND_PID" 2>/dev/null
    fi
    rm -f "$PID_DIR/backend.pid"
fi

# Also kill any lingering backend (python/uvicorn) processes
PYTHON_PIDS=$(pgrep -f "python.*src.web.app" 2>/dev/null)
UVICORN_PIDS=$(pgrep -f "uvicorn.*18765" 2>/dev/null)

if [ -n "$PYTHON_PIDS" ]; then
    echo "[$TIMESTAMP] Killing jiuwen_agents backend python (PIDs $PYTHON_PIDS)..." | tee -a "$LOG_FILE"
    kill $PYTHON_PIDS 2>/dev/null
fi

if [ -n "$UVICORN_PIDS" ]; then
    echo "[$TIMESTAMP] Killing jiuwen_agents backend uvicorn (PIDs $UVICORN_PIDS)..." | tee -a "$LOG_FILE"
    kill $UVICORN_PIDS 2>/dev/null
fi

# Stop frontend (Vite on port 8765)
if [ -f "$PID_DIR/frontend.pid" ]; then
    FRONTEND_PID=$(cat "$PID_DIR/frontend.pid")
    if kill -0 "$FRONTEND_PID" 2>/dev/null; then
        echo "[$TIMESTAMP] Stopping jiuwen_agents frontend (PID $FRONTEND_PID)..." | tee -a "$LOG_FILE"
        kill "$FRONTEND_PID" 2>/dev/null
    fi
    rm -f "$PID_DIR/frontend.pid"
fi

# Also kill any lingering vite processes on port 8765
VITE_PIDS=$(pgrep -f "vite.*8765" 2>/dev/null)
if [ -n "$VITE_PIDS" ]; then
    echo "[$TIMESTAMP] Killing jiuwen_agents frontend vite (PIDs $VITE_PIDS)..." | tee -a "$LOG_FILE"
    kill $VITE_PIDS 2>/dev/null
fi

# Check ports
sleep 2
PORT_8001=$(lsof -ti:8001 2>/dev/null)
PORT_8002=$(lsof -ti:8002 2>/dev/null)
PORT_8765=$(lsof -ti:8765 2>/dev/null)
PORT_8768=$(lsof -ti:8768 2>/dev/null)
PORT_18765=$(lsof -ti:18765 2>/dev/null)

if [ -n "$PORT_8001" ]; then
    echo "[$TIMESTAMP] jiuwen_nav port 8001 still in use, force-killing..." | tee -a "$LOG_FILE"
    kill -9 $PORT_8001 2>/dev/null
fi

if [ -n "$PORT_8002" ]; then
    echo "[$TIMESTAMP] jiuwen_pc port 8002 still in use, force-killing..." | tee -a "$LOG_FILE"
    kill -9 $PORT_8002 2>/dev/null
fi

if [ -n "$PORT_8765" ]; then
    echo "[$TIMESTAMP] frontend port 8765 still in use, force-killing..." | tee -a "$LOG_FILE"
    kill -9 $PORT_8765 2>/dev/null
fi

if [ -n "$PORT_8768" ]; then
    echo "[$TIMESTAMP] jiuwen_sa port 8768 still in use, force-killing..." | tee -a "$LOG_FILE"
    kill -9 $PORT_8768 2>/dev/null
fi

if [ -n "$PORT_18765" ]; then
    echo "[$TIMESTAMP] backend port 18765 still in use, force-killing..." | tee -a "$LOG_FILE"
    kill -9 $PORT_18765 2>/dev/null
fi

# Final check — report which agents are still alive by name
sleep 1
NAV_CHECK=$(pgrep -f "jiuwen_nav.a2a_server" 2>/dev/null)
PC_CHECK=$(pgrep -f "jiuwen_pc.a2a_server" 2>/dev/null)
SA_CHECK=$(pgrep -f "python.*jiuwen_sa.server" 2>/dev/null)
BACKEND_CHECK=$(pgrep -f "src.web.app" 2>/dev/null)
FRONTEND_CHECK=$(pgrep -f "vite" 2>/dev/null)

ALIVE=""
[ -n "$NAV_CHECK" ] && ALIVE="$ALIVE jiuwen_nav"
[ -n "$PC_CHECK" ] && ALIVE="$ALIVE jiuwen_pc"
[ -n "$SA_CHECK" ] && ALIVE="$ALIVE jiuwen_sa"
[ -n "$BACKEND_CHECK" ] && ALIVE="$ALIVE backend"
[ -n "$FRONTEND_CHECK" ] && ALIVE="$ALIVE frontend"

if [ -z "$ALIVE" ] && [ -z "$(lsof -i:8765 2>/dev/null)" ]; then
    echo "[$TIMESTAMP] Jiuwen Agents stopped successfully (jiuwen_nav, jiuwen_pc, jiuwen_sa, backend, frontend all gone)" | tee -a "$LOG_FILE"
else
    echo "[$TIMESTAMP] Warning: some services still running -$ALIVE" | tee -a "$LOG_FILE"
fi

echo "[$TIMESTAMP] Done" | tee -a "$LOG_FILE"