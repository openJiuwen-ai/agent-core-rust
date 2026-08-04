import { useEffect, useRef, useCallback, useState } from 'react';
import { webClient } from '../services/webClient';
import { useChatStore, useSessionStore } from '../stores';
import { AgentType, WebConnectionState } from '../types';

interface UseWebSocketOptions {
  onConnect?: (payload: Record<string, unknown>) => void;
  onDisconnect?: () => void;
  onError?: (error: string) => void;
}

interface UseWebSocketReturn {
  isConnected: boolean;
  connectionState: WebConnectionState;
  request: <T = unknown>(method: string, params?: Record<string, unknown>, options?: { timeoutMs?: number }) => Promise<T>;
  sendMessage: (content: string, sessionId: string, agentType: AgentType) => void;
  sendInit: (sessionId: string, agentType: AgentType) => void;
  stopGeneration: () => void;
}

export function useWebSocket(options: UseWebSocketOptions): UseWebSocketReturn {
  const [isConnected, setIsConnected] = useState(false);
  const [connectionState, setConnectionState] = useState<WebConnectionState>('idle');

  const onConnectRef = useRef(options.onConnect);
  const onDisconnectRef = useRef(options.onDisconnect);
  const onErrorRef = useRef(options.onError);

  useEffect(() => {
    onConnectRef.current = options.onConnect;
    onDisconnectRef.current = options.onDisconnect;
    onErrorRef.current = options.onError;
  }, [options.onConnect, options.onDisconnect, options.onError]);

  const request = useCallback(
    async <T = unknown>(method: string, params?: Record<string, unknown>, options?: { timeoutMs?: number }): Promise<T> => {
      return webClient.request<T>(method, params, options ?? {});
    },
    []
  );

  const sendMessage = useCallback(
    (content: string, sessionId: string, agentType: AgentType) => {
      if (!content.trim()) return;

      const { addMessage } = useChatStore.getState();
      addMessage({
        id: `user-${Date.now()}`,
        role: 'user',
        content,
        timestamp: new Date().toISOString(),
      });

      useChatStore.getState().setProcessing(true);
      useChatStore.getState().setThinking(true);

      void (async () => {
        try {
          await request('chat.send', {
            session_id: sessionId,
            agent_type: agentType,
            content,
          }, { timeoutMs: 10000 });
        } catch (error) {
          useChatStore.getState().setProcessing(false);
          useChatStore.getState().setThinking(false);
          const errorMsg = error instanceof Error ? error.message : 'Send message failed';
          onErrorRef.current?.(errorMsg);
          useChatStore.getState().addMessage({
            id: `error-${Date.now()}`,
            role: 'system',
            content: `Error: ${errorMsg}`,
            timestamp: new Date().toISOString(),
          });
        }
      })();
    },
    [request]
  );

  const sendInit = useCallback(
    (sessionId: string, agentType: AgentType) => {
      void (async () => {
        try {
          const payload = await request<Record<string, unknown>>('session.init', {
            session_id: sessionId,
            agent_type: agentType,
          });
          if (payload?.session_id) {
            useSessionStore.getState().setCurrentSessionId(payload.session_id as string);
          }
          onConnectRef.current?.(payload);
        } catch (error) {
          console.error('Init failed:', error);
        }
      })();
    },
    [request]
  );

  const stopGeneration = useCallback(() => {
    const { isProcessing } = useChatStore.getState();
    if (!isProcessing) return;

    // Finalize any active stream output
    const { currentStreamChunkId } = useChatStore.getState();
    if (currentStreamChunkId) {
      useChatStore.getState().finalizeStreamOutput();
    }

    // Clear processing state locally
    useChatStore.getState().setProcessing(false);
    useChatStore.getState().setThinking(false);

    // Add a "stopped" system message
    useChatStore.getState().addMessage({
      id: `stopped-${Date.now()}`,
      role: 'system',
      content: 'Generation stopped',
      timestamp: new Date().toISOString(),
    });

    // Tell the backend to cancel
    void (async () => {
      try {
        await request('chat.stop');
      } catch (error) {
        console.warn('Stop request failed:', error);
      }
    })();
  }, [request]);

  // Subscribe to events - use getState() for all store actions to avoid re-subscription
  useEffect(() => {
    const chat = useChatStore.getState;
    const session = useSessionStore.getState;

    const unsubs = [
      webClient.on('connection.ack', ({ payload }) => {
        session().setConnected(true);
        if (payload.session_id) {
          session().setCurrentSessionId(payload.session_id as string);
        }
        onConnectRef.current?.(payload);
      }),

      // chat.delta: append to current stream_output chunk, or create one if new
      webClient.on('chat.delta', ({ payload }) => {
        chat().setThinking(false);
        const content = typeof payload.content === 'string' ? payload.content : '';
        if (!content) return;
        const { currentStreamChunkId } = chat();
        if (!currentStreamChunkId) {
          const chunkId = `output-${Date.now()}`;
          chat().addStreamChunk({
            id: chunkId,
            type: 'stream_output',
            timestamp: new Date().toISOString(),
            content: '',
            isStreaming: true,
          });
          // Set currentStreamChunkId via direct set
          useChatStore.setState({ currentStreamChunkId: chunkId });
        }
        chat().appendStreamOutput(content);
      }),

      // chat.reasoning: add as reasoning chunk (merged with consecutive ones)
      webClient.on('chat.reasoning', ({ payload }) => {
        const content = typeof payload.content === 'string' ? payload.content : '';
        if (content) {
          chat().addStreamChunk({
            id: `reasoning-${Date.now()}`,
            type: 'reasoning',
            timestamp: new Date().toISOString(),
            content,
          });
        }
      }),

      // chat.tool_call: finalize any current stream_output, then add tool_call chunk
      webClient.on('chat.tool_call', ({ payload }) => {
        chat().setThinking(false);
        // Finalize current stream output if active
        const { currentStreamChunkId } = chat();
        if (currentStreamChunkId) {
          chat().finalizeStreamOutput();
        }
        chat().addStreamChunk({
          id: (payload.id as string) || `tc-${Date.now()}`,
          type: 'tool_call',
          timestamp: new Date().toISOString(),
          toolCallId: (payload.id as string) || '',
          toolName: (payload.name as string) || '',
          arguments: (payload.arguments as Record<string, unknown>) || {},
        });
      }),

      // chat.tool_result: add as standalone chunk
      webClient.on('chat.tool_result', ({ payload }) => {
        chat().addStreamChunk({
          id: `tr-${Date.now()}`,
          type: 'tool_result',
          timestamp: new Date().toISOString(),
          toolCallId: (payload.tool_call_id as string) || '',
          toolName: (payload.name as string) || '',
          result: (payload.result as string) || '',
          success: Boolean(payload.success),
        });
      }),

      // chat.final: finalize stream_output, add stats card, auto-save to backend
      webClient.on('chat.final', ({ payload }) => {
        chat().setThinking(false);
        chat().setProcessing(false);
        const response = typeof payload.response === 'string' ? payload.response : '';
        const { currentStreamChunkId } = chat();
        if (currentStreamChunkId) {
          chat().finalizeStreamOutput(response);
        } else if (response) {
          chat().addStreamChunk({
            id: `output-${Date.now()}`,
            type: 'stream_output',
            timestamp: new Date().toISOString(),
            content: response,
            isStreaming: false,
          });
        }
        const rawStats = payload.stats as Record<string, unknown> | undefined;
        if (rawStats) {
          chat().addStreamChunk({
            id: `stats-${Date.now()}`,
            type: 'task_stats',
            timestamp: new Date().toISOString(),
            stats: {
              modelCalls: Number(rawStats.model_calls || 0),
              toolCalls: Number(rawStats.tool_calls || 0),
              elapsedSeconds: Number(rawStats.elapsed_seconds || 0),
              inputTokens: Number(rawStats.input_tokens || 0),
              outputTokens: Number(rawStats.output_tokens || 0),
              totalTokens: Number(rawStats.total_tokens || 0),
            },
          });
        }
        // Auto-save session data to backend after each response
        const sid = session().currentSessionId;
        const agentType = session().currentAgentType;
        const createdAt = session().currentSessionCreatedAt ?? undefined;
        if (sid && agentType) {
          setTimeout(() => {
            chat().saveCurrentSession(sid, agentType, createdAt);
          }, 100);
        }
      }),

      // chat.error: finalize any streaming, add system error message
      webClient.on('chat.error', ({ payload }) => {
        chat().setThinking(false);
        chat().setProcessing(false);
        const errorMsg = typeof payload.message === 'string' ? payload.message : 'Unknown error';
        onErrorRef.current?.(errorMsg);
        chat().addMessage({
          id: `error-${Date.now()}`,
          role: 'system',
          content: `Error: ${errorMsg}`,
          timestamp: new Date().toISOString(),
        });
        const { currentStreamChunkId } = chat();
        if (currentStreamChunkId) {
          chat().finalizeStreamOutput();
        }
      }),

      // chat.progress: just set thinking indicator
      webClient.on('chat.progress', ({ payload }) => {
        const content = typeof payload.content === 'string' ? payload.content : '';
        if (content) {
          chat().setThinking(true);
        }
      }),

      // chat.stopped: backend confirmed stop, ensure local state is clean
      webClient.on('chat.stopped', () => {
        chat().setThinking(false);
        chat().setProcessing(false);
        const { currentStreamChunkId } = chat();
        if (currentStreamChunkId) {
          chat().finalizeStreamOutput();
        }
      }),
    ];

    return () => {
      unsubs.forEach((fn) => fn());
    };
  }, []);

  // Connect on mount, disconnect on unmount
  useEffect(() => {
    void webClient.connect().catch((error) => {
      const errorMsg = error instanceof Error ? error.message : 'WebSocket connection error';
      onErrorRef.current?.(errorMsg);
    });

    return () => {
      void webClient.disconnect();
      useChatStore.getState().clearMessages();
      useSessionStore.getState().setConnected(false);
    };
  }, []);

  // Track connection state
  useEffect(() => {
    const unsub = webClient.onStateChange((state) => {
      setConnectionState(state);
      const connected = state === 'ready';
      setIsConnected(connected);
      useSessionStore.getState().setConnected(connected);
      if (!connected && (state === 'reconnecting' || state === 'closed')) {
        onDisconnectRef.current?.();
      }
    });
    return () => unsub();
  }, []);

  return {
    isConnected,
    connectionState,
    request,
    sendMessage,
    sendInit,
    stopGeneration,
  };
}