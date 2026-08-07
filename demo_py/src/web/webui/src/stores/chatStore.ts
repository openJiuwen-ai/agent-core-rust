import { create } from 'zustand';
import { Message, StreamChunk } from '../types';
import { saveSessionData, getSessionData, deleteSessionData as apiDeleteSession } from '../services/sessionApi';

interface SessionChatData {
  messages: Message[];
  streamChunks: StreamChunk[];
}

interface ChatState {
  messages: Message[];
  streamChunks: StreamChunk[];
  isProcessing: boolean;
  isThinking: boolean;
  currentStreamChunkId: string | null;
  // In-memory cache for loaded session data
  sessionDataMap: Record<string, SessionChatData>;
  // Pending text to fill into the chat input (one-shot signal consumed by
  // InputArea). Set by TestCasesPanel on click; InputArea reads+clears it and
  // fills the textarea WITHOUT submitting (user edits then presses Send).
  pendingInput: string | null;
  setPendingInput: (v: string | null) => void;

  addMessage: (message: Message) => void;
  addStreamChunk: (chunk: StreamChunk) => void;
  appendStreamOutput: (content: string) => void;
  finalizeStreamOutput: (finalContent?: string) => void;
  setProcessing: (status: boolean) => void;
  setThinking: (status: boolean) => void;
  clearMessages: () => void;
  saveCurrentSession: (sessionId: string, agentType: string, createdAt?: string) => void;
  loadSession: (sessionId: string) => void;
  deleteSessionData: (sessionId: string) => void;
}

export const useChatStore = create<ChatState>((set, get) => ({
  messages: [],
  streamChunks: [],
  isProcessing: false,
  isThinking: false,
  currentStreamChunkId: null,
  sessionDataMap: {},
  pendingInput: null,
  setPendingInput: (v) => set({ pendingInput: v }),

  addMessage: (message) => {
    set((state) => ({
      messages: [...state.messages, message],
    }));
  },

  addStreamChunk: (chunk) => {
    set((state) => {
      const chunks = state.streamChunks;
      if (chunk.type === 'reasoning' && chunks.length > 0) {
        const last = chunks[chunks.length - 1];
        if (last.type === 'reasoning') {
          const merged: StreamChunk = {
            ...last,
            content: (last.content || '') + (chunk.content || ''),
          };
          return { streamChunks: [...chunks.slice(0, -1), merged] };
        }
      }
      if (chunk.type === 'stream_output' && chunks.length > 0) {
        const last = chunks[chunks.length - 1];
        if (last.type === 'stream_output' && last.id === chunk.id) {
          const merged: StreamChunk = {
            ...last,
            content: (last.content || '') + (chunk.content || ''),
          };
          return { streamChunks: [...chunks.slice(0, -1), merged] };
        }
      }
      return { streamChunks: [...chunks, chunk] };
    });
  },

  appendStreamOutput: (content) => {
    const { currentStreamChunkId } = get();
    if (!currentStreamChunkId) return;
    set((state) => ({
      streamChunks: state.streamChunks.map((chunk) =>
        chunk.id === currentStreamChunkId
          ? { ...chunk, content: (chunk.content || '') + content }
          : chunk
      ),
    }));
  },

  finalizeStreamOutput: (finalContent) => {
    const { currentStreamChunkId } = get();
    if (!currentStreamChunkId) return;
    set((state) => ({
      streamChunks: state.streamChunks.map((chunk) =>
        chunk.id === currentStreamChunkId
          ? {
              ...chunk,
              ...(finalContent ? { content: finalContent } : {}),
              isStreaming: false,
            }
          : chunk
      ),
      currentStreamChunkId: null,
    }));
  },

  setProcessing: (status) => {
    set({ isProcessing: status });
  },

  setThinking: (status) => {
    set({ isThinking: status });
  },

  clearMessages: () => {
    set({
      messages: [],
      streamChunks: [],
      currentStreamChunkId: null,
      isProcessing: false,
      isThinking: false,
    });
  },

  saveCurrentSession: (sessionId, agentType, createdAt) => {
    if (!sessionId) return;
    const { messages, streamChunks, sessionDataMap } = get();
    // Update in-memory cache
    const data = { messages, streamChunks };
    const updated = { ...sessionDataMap, [sessionId]: data };
    set({ sessionDataMap: updated });
    // Persist to backend
    saveSessionData(sessionId, agentType, messages, streamChunks, messages.length, createdAt)
      .catch(err => console.warn('Failed to save session to backend:', err));
  },

  loadSession: (sessionId) => {
    if (!sessionId) return;
    const { sessionDataMap } = get();
    // Check in-memory cache first
    const cached = sessionDataMap[sessionId];
    if (cached) {
      set({
        messages: cached.messages,
        streamChunks: cached.streamChunks,
        currentStreamChunkId: null,
        isProcessing: false,
        isThinking: false,
      });
      return;
    }
    // Load from backend
    getSessionData(sessionId)
      .then(data => {
        if (data) {
          set({
            messages: data.messages,
            streamChunks: data.streamChunks,
            currentStreamChunkId: null,
            isProcessing: false,
            isThinking: false,
            sessionDataMap: { ...sessionDataMap, [sessionId]: data },
          });
        } else {
          set({
            messages: [],
            streamChunks: [],
            currentStreamChunkId: null,
            isProcessing: false,
            isThinking: false,
          });
        }
      })
      .catch(err => {
        console.warn('Failed to load session from backend:', err);
        // Fallback to empty state
        set({
          messages: [],
          streamChunks: [],
          currentStreamChunkId: null,
          isProcessing: false,
          isThinking: false,
        });
      });
  },

  deleteSessionData: (sessionId) => {
    const { sessionDataMap } = get();
    const updated = { ...sessionDataMap };
    delete updated[sessionId];
    set({ sessionDataMap: updated });
    // Delete from backend
    apiDeleteSession(sessionId)
      .catch(err => console.warn('Failed to delete session from backend:', err));
  },
}));