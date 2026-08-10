import { useCallback, useState, useRef } from 'react';
import { useSessionStore, useChatStore } from '../../stores';
import { AGENT_INFO } from '../../types';
import { TestCasesPanel } from './TestCasesPanel';

interface SessionSidebarProps {
  onNewSession: () => Promise<void>;
  onSelectSession: (sessionId: string) => void;
}

export function SessionSidebar({ onNewSession, onSelectSession }: SessionSidebarProps) {
  const allSessions = useSessionStore((s) => s.sessions);
  const currentAgentType = useSessionStore((s) => s.currentAgentType);
  const currentSessionId = useSessionStore((s) => s.currentSessionId);
  const sidebarWidth = useSessionStore((s) => s.sidebarWidth);
  // Only show sessions for the current agent
  const sessions = allSessions.filter(s => s.agent_type === currentAgentType);
  const [isLoading, setIsLoading] = useState(false);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  const handleNewSession = useCallback(async () => {
    setIsLoading(true);
    try {
      await onNewSession();
    } finally {
      setIsLoading(false);
    }
  }, [onNewSession]);

  const handleSelectSession = useCallback((sessionId: string) => {
    if (confirmDeleteId) return; // Don't switch while confirming delete
    onSelectSession(sessionId);
  }, [onSelectSession, confirmDeleteId]);

  const handleDeleteSession = useCallback((sessionId: string) => {
    useSessionStore.getState().removeSession(sessionId);
    useChatStore.getState().deleteSessionData(sessionId);
    if (sessionId === currentSessionId) {
      // Find remaining sessions for the current agent only
      const agentType = useSessionStore.getState().currentAgentType;
      const remaining = useSessionStore.getState().sessions.filter(s => s.agent_type === agentType);
      if (remaining.length > 0) {
        const newId = remaining[0].session_id;
        useSessionStore.getState().setCurrentSessionId(newId);
        useChatStore.getState().loadSession(newId);
      } else {
        useSessionStore.getState().setCurrentSessionId(null);
        useChatStore.getState().clearMessages();
      }
    }
    setConfirmDeleteId(null);
  }, [currentSessionId]);

  const handleDeleteClick = useCallback((e: React.MouseEvent, sessionId: string) => {
    e.stopPropagation();
    setConfirmDeleteId(sessionId);
  }, []);

  const handleDeleteCancel = useCallback(() => {
    setConfirmDeleteId(null);
  }, []);

  return (
    <aside
      className="nav resizable"
      style={{ width: sidebarWidth }}
    >
      <div className="flex items-center justify-between mb-4">
        <h2 className="text-accent font-semibold">Chats</h2>
        <div className="flex gap-2">
          <button
            onClick={handleNewSession}
            disabled={isLoading}
            className="btn primary text-sm font-semibold !px-3 !py-1.5"
          >
            + New
          </button>
        </div>
      </div>

      <div className="flex-1 min-h-0 overflow-y-auto space-y-2">
        {!sessions || sessions.length === 0 ? (
          <div className="text-muted text-sm text-center py-4">
            No sessions yet
          </div>
        ) : (
          sessions.map((session) => {
            const agentInfo = AGENT_INFO[session.agent_type];
            const isActive = session.session_id === currentSessionId;
            const isConfirming = confirmDeleteId === session.session_id;
            return (
              <div
                key={session.session_id}
                className={`p-3 rounded-lg transition-all ${
                  isActive
                    ? 'bg-border border border-accent'
                    : 'bg-bg border border-border hover:bg-border hover:border-accent'
                } ${isConfirming ? '' : 'cursor-pointer'}`}
                onClick={() => handleSelectSession(session.session_id)}
              >
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-2 min-w-0">
                    <span className="text-xs bg-secondary px-1.5 py-0.5 rounded text-muted flex-shrink-0">
                      {agentInfo?.badge || '?'}
                    </span>
                    <span className="font-semibold text-sm truncate">
                      {session.name || session.session_id}
                    </span>
                  </div>
                  {isConfirming ? (
                    <div className="flex gap-1 flex-shrink-0">
                      <button
                        onClick={(e) => { e.stopPropagation(); handleDeleteSession(session.session_id); }}
                        className="px-2 py-1 bg-danger text-white rounded text-xs hover:bg-danger/80 font-semibold"
                      >
                        Delete
                      </button>
                      <button
                        onClick={(e) => { e.stopPropagation(); handleDeleteCancel(); }}
                        className="px-2 py-1 bg-border text-text rounded text-xs hover:bg-border/80"
                      >
                        Cancel
                      </button>
                    </div>
                  ) : (
                    <button
                      onClick={(e) => handleDeleteClick(e, session.session_id)}
                      className="flex-shrink-0 ml-1 w-7 h-7 flex items-center justify-center rounded-md text-danger/60 hover:text-danger hover:bg-danger/20 text-lg font-bold transition-colors border border-transparent hover:border-danger/40"
                      title="Delete session"
                    >
                      ×
                    </button>
                  )}
                </div>
                <div className="flex justify-between text-xs text-muted mt-1">
                  <span>{session.message_count || 0} msgs</span>
                  <span>{formatTime(session.updated_at)}</span>
                </div>
              </div>
            );
          })
        )}
      </div>

      {/* 测试用例 —— 左侧栏下半部分；点击填入聊天框，不自动发送 */}
      <TestCasesPanel />

      {/* Resize handle - drag right edge to change width */}
      <ResizeHandle />
    </aside>
  );
}

function ResizeHandle() {
  const isDragging = useRef(false);
  const startX = useRef(0);
  const startWidth = useRef(0);

  const handleMouseDown = useCallback((e: React.MouseEvent) => {
    e.preventDefault();
    isDragging.current = true;
    startX.current = e.clientX;
    startWidth.current = useSessionStore.getState().sidebarWidth;

    const handleMouseMove = (ev: MouseEvent) => {
      if (!isDragging.current) return;
      const delta = ev.clientX - startX.current;
      const newWidth = startWidth.current + delta;
      useSessionStore.getState().setSidebarWidth(newWidth);
    };

    const handleMouseUp = () => {
      isDragging.current = false;
      document.removeEventListener('mousemove', handleMouseMove);
      document.removeEventListener('mouseup', handleMouseUp);
    };

    document.addEventListener('mousemove', handleMouseMove);
    document.addEventListener('mouseup', handleMouseUp);
  }, []);

  return (
    <div
      className="absolute top-0 right-0 w-2 h-full cursor-col-resize hover:bg-accent/30 active:bg-accent/50 z-10"
      onMouseDown={handleMouseDown}
    />
  );
}

function formatTime(isoString?: string): string {
  if (!isoString) return 'recent';
  try {
    const date = new Date(isoString);
    const now = new Date();
    const diff = now.getTime() - date.getTime();
    if (diff < 24 * 60 * 60 * 1000) {
      return date.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
    }
    if (diff < 7 * 24 * 60 * 60 * 1000) {
      const days = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
      return days[date.getDay()];
    }
    return date.toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
  } catch {
    return 'recent';
  }
}