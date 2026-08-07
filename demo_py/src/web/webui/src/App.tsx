import { useState, useCallback, useEffect, useRef } from 'react';
import { ChatPanel } from './components/ChatPanel';
import { SessionSidebar } from './components/SessionSidebar';
import { AgentSwitcher } from './components/AgentSwitcher';
import { StatusBar } from './components/StatusBar';
import { SettingsPanel } from './components/SettingsPanel';
import { useWebSocket } from './hooks/useWebSocket';
import { useSessionStore, useChatStore } from './stores';
import { AgentType, generateSessionId } from './types';
import { saveSessionData } from './services/sessionApi';
import './App.css';

const AGENT_WELCOME: Record<AgentType, string> = {
  jiuwen_sa: 'Jiuwen-SA ReActAgent ready. Tools: bash, browser_search, browser_navigate, skills.',
  jiuwen_nav: 'Jiuwen-Nav Agent ready. Specialized for web navigation.',
  jiuwen_pc: 'Jiuwen-PC Agent ready. Specialized for PC control and GUI automation.',
};

function App() {
  const [settingsVisible, setSettingsVisible] = useState(false);
  const { clearMessages, setProcessing, setThinking, saveCurrentSession, loadSession } = useChatStore();
  const { currentAgentType, setCurrentAgentType, addSession, currentSessionId, loadSessions, loadSaInfo, loadNavInfo, loadPcInfo } = useSessionStore();

  const {
    isConnected,
    request,
    sendMessage,
    sendInit,
    stopGeneration,
  } = useWebSocket({
    onConnect: () => {
      console.log('Connected to gateway');
    },
    onDisconnect: () => {
      console.log('Disconnected');
    },
    onError: (error) => {
      console.error('WebSocket error:', error);
    },
  });

  // On connect: load sessions from backend, then init
  const initDoneRef = useRef(false);

  useEffect(() => {
    if (!isConnected || initDoneRef.current) return;
    initDoneRef.current = true;

    void (async () => {
      // Load existing sessions from backend for current agent
      const sessions = await loadSessions(currentAgentType);

      if (sessions.length > 0) {
        // Use most recent session for current agent
        const sid = sessions[0].session_id;
        useSessionStore.getState().setCurrentSessionId(sid);
        useChatStore.getState().loadSession(sid);
        useSessionStore.setState({ currentSessionCreatedAt: sessions[0].created_at });
        sendInit(sid, currentAgentType);
      } else {
        // No existing sessions, create a new one
        const sid = generateSessionId(currentAgentType, []);
        const now = new Date().toISOString();
        useSessionStore.getState().setCurrentSessionId(sid);
        useSessionStore.setState({ currentSessionCreatedAt: now });
        addSession({
          session_id: sid,
          agent_type: currentAgentType,
          created_at: now,
          updated_at: now,
          message_count: 0,
        });
        // Save new session to backend immediately
        await saveSessionData(sid, currentAgentType, [], [], 0, now);
        sendInit(sid, currentAgentType);
      }
    })();
  }, [isConnected, currentAgentType, sendInit, addSession, loadSession, loadSessions]);

  // Fetch initial config on connect
  useEffect(() => {
    if (!isConnected) return;
    void (async () => {
      try {
        const config = await request('config.get');
        useSessionStore.getState().setConfig(config as Record<string, unknown>);
      } catch (e) {
        console.warn('Failed to fetch config:', e);
      }
    })();
  }, [isConnected, request]);

  // Fetch each agent's core backend (python/rust) on mount. Re-fetched on
  // agent switch to keep the badge correct after a backend restart. nav/pc are
  // standalone A2A services probed at /health (the rust A2A server mounts it).
  useEffect(() => {
    loadSaInfo();
    loadNavInfo();
    loadPcInfo();
  }, [loadSaInfo, loadNavInfo, loadPcInfo]);

  const handleNewSession = useCallback(async () => {
    // Save current session before switching
    if (currentSessionId) {
      saveCurrentSession(currentSessionId, currentAgentType);
    }
    clearMessages();
    setProcessing(false);
    setThinking(false);
    const existingIds = useSessionStore.getState().sessions.map(s => s.session_id);
    const sessionId = generateSessionId(currentAgentType, existingIds);
    const now = new Date().toISOString();
    useSessionStore.getState().setCurrentSessionId(sessionId);
    useSessionStore.setState({ currentSessionCreatedAt: now });
    addSession({
      session_id: sessionId,
      agent_type: currentAgentType,
      created_at: now,
      updated_at: now,
      message_count: 0,
    });
    // Save new session to backend immediately
    await saveSessionData(sessionId, currentAgentType, [], [], 0, now);
    sendInit(sessionId, currentAgentType);
  }, [clearMessages, currentAgentType, currentSessionId, sendInit, addSession, setProcessing, setThinking, saveCurrentSession]);

  const handleSwitchAgent = useCallback(async (agentType: AgentType) => {
    if (agentType === currentAgentType) return;
    // Save current session before switching
    if (currentSessionId) {
      saveCurrentSession(currentSessionId, currentAgentType);
    }
    setCurrentAgentType(agentType);

    // Refresh the switched-to agent's core badge (python/rust); re-fetch keeps
    // the badge correct after a backend restart.
    if (agentType === 'jiuwen_nav') {
      loadNavInfo();
    } else if (agentType === 'jiuwen_pc') {
      loadPcInfo();
    } else {
      loadSaInfo();
    }

    // Load sessions from backend for the new agent (async, wait for result)
    const agentSessions = await loadSessions(agentType);

    if (agentSessions.length > 0) {
      // Load the most recent session for this agent
      const targetSession = agentSessions[0];
      useSessionStore.getState().setCurrentSessionId(targetSession.session_id);
      useSessionStore.setState({ currentSessionCreatedAt: targetSession.created_at });
      loadSession(targetSession.session_id);
    } else {
      // No existing session, create a new one
      clearMessages();
      setProcessing(false);
      setThinking(false);
      const sessionId = generateSessionId(agentType, []);
      const now = new Date().toISOString();
      useSessionStore.getState().setCurrentSessionId(sessionId);
      useSessionStore.setState({ currentSessionCreatedAt: now });
      addSession({
        session_id: sessionId,
        agent_type: agentType,
        created_at: now,
        updated_at: now,
        message_count: 0,
      });
      // Save new session to backend immediately
      await saveSessionData(sessionId, agentType, [], [], 0, now);
      sendInit(sessionId, agentType);
    }
  }, [currentAgentType, currentSessionId, setCurrentAgentType, clearMessages, sendInit, setProcessing, setThinking, saveCurrentSession, addSession, loadSession, loadSessions]);

  const handleSendMessage = useCallback((content: string) => {
    const sessionId = useSessionStore.getState().currentSessionId;
    if (!sessionId) {
      const newSid = generateSessionId(currentAgentType, []);
      const now = new Date().toISOString();
      useSessionStore.getState().setCurrentSessionId(newSid);
      useSessionStore.setState({ currentSessionCreatedAt: now });
      addSession({
        session_id: newSid,
        agent_type: currentAgentType,
        created_at: now,
        updated_at: now,
        message_count: 0,
      });
      void saveSessionData(newSid, currentAgentType, [], [], 0, now);
      sendInit(newSid, currentAgentType);
      sendMessage(content, newSid, currentAgentType);
      return;
    }
    sendMessage(content, sessionId, currentAgentType);
  }, [currentAgentType, sendMessage, sendInit, addSession]);

  const handleClearHistory = useCallback(() => {
    clearMessages();
  }, [clearMessages]);

  // Handle session selection from sidebar - save current, load target
  const handleSelectSession = useCallback((sessionId: string) => {
    if (sessionId === currentSessionId) return;
    // Save current session data
    if (currentSessionId) {
      saveCurrentSession(currentSessionId, currentAgentType);
    }
    // Switch to target session
    useSessionStore.getState().setCurrentSessionId(sessionId);
    // Find createdAt for this session
    const targetSession = useSessionStore.getState().sessions.find(s => s.session_id === sessionId);
    if (targetSession) {
      useSessionStore.setState({ currentSessionCreatedAt: targetSession.created_at });
    }
    loadSession(sessionId);
  }, [currentSessionId, currentAgentType, saveCurrentSession, loadSession]);

  return (
    <div className="shell">
      {/* Main content: sidebar + chat area */}
      <div className="content">
        {/* Left: Session sidebar */}
        <SessionSidebar onNewSession={handleNewSession} onSelectSession={handleSelectSession} />

        {/* Right: chat area with header, messages, input */}
        <div className="chat-area">
          {/* Chat header: agent tabs + controls */}
          <div className="chat-header">
            <div className="flex items-center gap-4">
              <AgentSwitcher currentAgent={currentAgentType} onSwitch={handleSwitchAgent} />
            </div>
            <div className="flex items-center gap-3">
              <div className="pill">
                <span className={`statusDot ${isConnected ? 'ok' : ''}`} />
                <span className="mono text-sm">
                  {isConnected ? 'Connected' : 'Disconnected'}
                </span>
              </div>
              <button className="btn" onClick={handleClearHistory}>
                Clear
              </button>
              <button className="btn" onClick={() => setSettingsVisible(!settingsVisible)}>
                Settings
              </button>
            </div>
          </div>

          {/* Chat messages + input */}
          <div className="flex-1 min-h-0">
            <ChatPanel
              onSendMessage={handleSendMessage}
              onStop={stopGeneration}
              welcomeMessage={AGENT_WELCOME[currentAgentType]}
            />
          </div>

          {/* Status bar */}
          <StatusBar />
        </div>

        {/* Settings panel (optional, right side) */}
        {settingsVisible && (
          <SettingsPanel onClose={() => setSettingsVisible(false)} />
        )}
      </div>

      {/* Connection status toast */}
      {!isConnected && (
        <div className="fixed top-4 left-1/2 -translate-x-1/2 px-4 py-2 bg-secondary rounded-lg border border-border text-sm text-muted animate-rise z-50">
          Connecting to server...
        </div>
      )}
    </div>
  );
}

export default App;