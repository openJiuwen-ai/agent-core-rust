import { create } from 'zustand';
import { AgentType, Session } from '../types';
import { listSessions } from '../services/sessionApi';

const DEFAULT_AGENT: AgentType = 'jiuwen_sa';

interface SessionState {
  currentAgentType: AgentType;
  currentSessionId: string | null;
  currentSessionCreatedAt: string | null;
  sessions: Session[];
  isConnected: boolean;
  config: Record<string, unknown> | null;
  sidebarWidth: number;
  /** Which core the jiuwen_sa agent runs on ("python"/"rust"), or null if not fetched. */
  saCoreBackend: string | null;
  /** Which core the jiuwen_nav A2A server runs on ("python"/"rust"), or null. */
  navCoreBackend: string | null;
  /** Which core the jiuwen_pc A2A server runs on ("python"/"rust"), or null. */
  pcCoreBackend: string | null;

  setCurrentAgentType: (agentType: AgentType) => void;
  setCurrentSessionId: (sessionId: string | null) => void;
  setSessions: (sessions: Session[]) => void;
  setConnected: (connected: boolean) => void;
  setConfig: (config: Record<string, unknown>) => void;
  addSession: (session: Session) => void;
  removeSession: (sessionId: string) => void;
  setSidebarWidth: (width: number) => void;
  loadSessions: (agentType?: AgentType) => Promise<Session[]>;
  loadSaInfo: () => Promise<void>;
  loadNavInfo: () => Promise<void>;
  loadPcInfo: () => Promise<void>;
}

export const useSessionStore = create<SessionState>((set, get) => ({
  currentAgentType: DEFAULT_AGENT,
  currentSessionId: null,
  currentSessionCreatedAt: null,
  sessions: [],
  isConnected: false,
  config: null,
  sidebarWidth: 260,
  saCoreBackend: null,
  navCoreBackend: null,
  pcCoreBackend: null,

  setCurrentAgentType: (agentType) => {
    set({ currentAgentType: agentType });
  },

  setCurrentSessionId: (sessionId) => {
    set({ currentSessionId: sessionId });
  },

  setSessions: (sessions) => {
    set({ sessions });
  },

  setConnected: (connected) => {
    set({ isConnected: connected });
  },

  setConfig: (config) => {
    set({ config });
  },

  addSession: (session) => {
    set((state) => ({
      sessions: [session, ...state.sessions.filter(s => s.session_id !== session.session_id)],
    }));
  },

  removeSession: (sessionId) => {
    set((state) => ({
      sessions: state.sessions.filter(s => s.session_id !== sessionId),
    }));
  },

  setSidebarWidth: (width) => {
    set({ sidebarWidth: Math.max(180, Math.min(500, width)) });
  },

  loadSessions: async (agentType) => {
    const type = agentType || get().currentAgentType;
    try {
      const sessions = await listSessions(type);
      set({ sessions });
      return sessions;
    } catch (err) {
      console.warn('Failed to load sessions from backend:', err);
      return [];
    }
  },

  loadSaInfo: async () => {
    // jiuwen_sa runs as a standalone service; /api/sa_info probes its /health
    // for the core backend (python/rust). Re-fetch on agent switch keeps the
    // badge correct after a backend restart.
    try {
      const resp = await fetch('/api/sa_info');
      const data = await resp.json();
      set({ saCoreBackend: data.core_backend ?? 'unknown' });
    } catch (err) {
      console.warn('Failed to fetch sa info:', err);
      set({ saCoreBackend: 'unknown' });
    }
  },

  loadNavInfo: async () => {
    // jiuwen_nav runs as a standalone A2A service; /api/nav_info probes its
    // /health (the rust A2A server mounts GET /health returning core_backend).
    try {
      const resp = await fetch('/api/nav_info');
      const data = await resp.json();
      set({ navCoreBackend: data.core_backend ?? 'unknown' });
    } catch (err) {
      console.warn('Failed to fetch nav info:', err);
      set({ navCoreBackend: 'unknown' });
    }
  },

  loadPcInfo: async () => {
    // jiuwen_pc runs as a standalone A2A service; /api/pc_info probes its
    // /health (the rust A2A server mounts GET /health returning core_backend).
    try {
      const resp = await fetch('/api/pc_info');
      const data = await resp.json();
      set({ pcCoreBackend: data.core_backend ?? 'unknown' });
    } catch (err) {
      console.warn('Failed to fetch pc info:', err);
      set({ pcCoreBackend: 'unknown' });
    }
  },
}));