import { WebConnectOptions, WebConnectionState, WebError, WebRequestOptions, WsRequest, WsResponse, WsEvent } from '../types';

type EventHandler = (event: WsEvent) => void;
type StateHandler = (state: WebConnectionState) => void;

interface PendingRequest {
  resolve: (value: unknown) => void;
  reject: (reason?: unknown) => void;
  timeoutId: number;
}

const MAX_RECONNECT_ATTEMPTS = 5;
const DEFAULT_TIMEOUT_MS = 15000;

class WebClient {
  private ws: WebSocket | null = null;
  private state: WebConnectionState = 'idle';
  private handlers = new Map<string, Set<EventHandler>>();
  private stateHandlers = new Set<StateHandler>();
  private pending = new Map<string, PendingRequest>();
  private reconnectTimer: number | null = null;
  private reconnectAttempts = 0;
  private manualClose = false;
  private connectPromise: Promise<void> | null = null;
  private lastConnectOptions: WebConnectOptions = {};
  private requestSeq = 0;

  getState(): WebConnectionState {
    return this.state;
  }

  on(eventName: string, handler: EventHandler): () => void {
    const set = this.handlers.get(eventName) ?? new Set<EventHandler>();
    set.add(handler);
    this.handlers.set(eventName, set);
    return () => {
      const target = this.handlers.get(eventName);
      if (!target) return;
      target.delete(handler);
      if (target.size === 0) this.handlers.delete(eventName);
    };
  }

  onStateChange(handler: StateHandler): () => void {
    this.stateHandlers.add(handler);
    return () => this.stateHandlers.delete(handler);
  }

  async connect(options: WebConnectOptions = {}): Promise<void> {
    if (this.ws?.readyState === WebSocket.OPEN) return;
    if (this.connectPromise) return this.connectPromise;

    this.lastConnectOptions = options;
    this.manualClose = false;
    this.updateState(this.reconnectAttempts > 0 ? 'reconnecting' : 'connecting');

    const url = this.buildWsUrl(options);
    this.connectPromise = new Promise<void>((resolve, reject) => {
      const ws = new WebSocket(url);
      this.ws = ws;

      ws.onopen = () => {
        this.reconnectAttempts = 0;
        this.updateState('ready');
        this.connectPromise = null;
        resolve();
      };

      ws.onmessage = (event) => {
        this.handleIncoming(event.data);
      };

      ws.onerror = () => {
        const error = this.createWebError('WebSocket error', 'WS_ERROR', undefined, true);
        this.connectPromise = null;
        if (this.state !== 'ready') reject(error);
      };

      ws.onclose = (closeEvent) => {
        this.ws = null;
        this.connectPromise = null;
        this.rejectAllPending(
          this.createWebError(`Connection closed (${closeEvent.code})`, 'WS_DISCONNECTED', undefined, true)
        );
        if (this.manualClose || closeEvent.code === 1000) {
          this.updateState('closed');
          return;
        }
        this.scheduleReconnect();
      };
    });

    return this.connectPromise;
  }

  disconnect(reason = 'User disconnect'): Promise<void> {
    this.manualClose = true;
    this.clearReconnectTimer();
    this.rejectAllPending(
      this.createWebError('Connection closed', 'WS_CLOSED', undefined, false)
    );
    const currentWs = this.ws;
    let closedPromise = Promise.resolve();
    if (currentWs) {
      closedPromise = new Promise<void>((resolve) => {
        const timeoutId = window.setTimeout(() => resolve(), 800);
        currentWs.addEventListener('close', () => {
          window.clearTimeout(timeoutId);
          resolve();
        }, { once: true });
        currentWs.close(1000, reason);
      });
    }
    this.ws = null;
    this.connectPromise = null;
    this.updateState('closed');
    return closedPromise;
  }

  async request<T = unknown>(
    method: string,
    params?: Record<string, unknown>,
    options: WebRequestOptions = {}
  ): Promise<T> {
    await this.ensureReady();

    if (!this.ws || this.ws.readyState !== WebSocket.OPEN) {
      throw this.createWebError('Connection unavailable', 'WS_NOT_READY', undefined, true);
    }

    const id = this.generateRequestId();
    const timeoutMs = options.timeoutMs ?? DEFAULT_TIMEOUT_MS;
    const message: WsRequest = {
      type: 'req',
      id,
      method,
      params: params ?? {},
    };

    return new Promise<T>((resolve, reject) => {
      const timeoutId = window.setTimeout(() => {
        this.pending.delete(id);
        reject(this.createWebError('Request timeout', 'REQUEST_TIMEOUT', id, true));
      }, timeoutMs);

      this.pending.set(id, {
        resolve: (value) => resolve(value as T),
        reject,
        timeoutId,
      });

      this.ws?.send(JSON.stringify(message));
    });
  }

  private async ensureReady(): Promise<void> {
    if (this.ws?.readyState === WebSocket.OPEN && this.state === 'ready') return;
    await this.connect(this.lastConnectOptions);
  }

  private handleIncoming(rawData: string): void {
    let parsed: unknown;
    try {
      parsed = JSON.parse(rawData);
    } catch {
      return;
    }

    const msg = parsed as Record<string, unknown>;

    if (msg.type === 'res') {
      this.resolvePending(msg as unknown as WsResponse);
      return;
    }

    if (msg.type === 'event') {
      const eventName = typeof msg.event === 'string' ? msg.event : '';
      if (!eventName) return;
      const payload = (typeof msg.payload === 'object' && msg.payload !== null)
        ? msg.payload as Record<string, unknown>
        : {};
      this.dispatchEvent({
        type: 'event',
        event: eventName,
        payload,
      });
      return;
    }

    // Legacy format: { type: "stream", content: "..." } etc.
    // Map to new event names
    const legacyMap: Record<string, string> = {
      stream: 'chat.delta',
      reasoning: 'chat.reasoning',
      tool_call: 'chat.tool_call',
      tool_result: 'chat.tool_result',
      done: 'chat.final',
      error: 'chat.error',
      ready: 'connection.ack',
      progress: 'chat.progress',
    };
    const legacyType = typeof msg.type === 'string' ? msg.type : '';
    const mappedEvent = legacyMap[legacyType];
    if (mappedEvent) {
      this.dispatchEvent({
        type: 'event',
        event: mappedEvent,
        payload: msg as Record<string, unknown>,
      });
    }
  }

  private resolvePending(message: WsResponse): void {
    const pending = this.pending.get(message.id);
    if (!pending) return;
    window.clearTimeout(pending.timeoutId);
    this.pending.delete(message.id);
    if (message.ok) {
      pending.resolve(message.payload ?? {});
    } else {
      pending.reject(
        this.createWebError(message.error ?? 'Request failed', message.code, message.id, true)
      );
    }
  }

  private dispatchEvent(event: WsEvent): void {
    const handlers = this.handlers.get(event.event);
    if (!handlers || handlers.size === 0) return;
    handlers.forEach((handler) => handler(event));
  }

  private scheduleReconnect(): void {
    this.clearReconnectTimer();
    this.reconnectAttempts += 1;
    this.updateState('reconnecting');
    const delay =
      this.reconnectAttempts <= MAX_RECONNECT_ATTEMPTS
        ? Math.min(1000 * 2 ** (this.reconnectAttempts - 1), 30000)
        : 2000;
    this.reconnectTimer = window.setTimeout(() => {
      void this.connect(this.lastConnectOptions);
    }, delay);
  }

  private clearReconnectTimer(): void {
    if (this.reconnectTimer !== null) {
      window.clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
  }

  private rejectAllPending(error: WebError): void {
    this.pending.forEach((entry) => {
      window.clearTimeout(entry.timeoutId);
      entry.reject(error);
    });
    this.pending.clear();
  }

  private updateState(state: WebConnectionState): void {
    this.state = state;
    this.stateHandlers.forEach((handler) => handler(state));
  }

  private buildWsUrl(options: WebConnectOptions): string {
    const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const host = window.location.host;
    const base = `${protocol}//${host}`;
    const params = new URLSearchParams();
    if (options.sessionId) params.set('session_id', options.sessionId);
    if (options.agentType) params.set('agent_type', options.agentType);
    const query = params.toString();
    return query ? `${base}/ws/gateway?${query}` : `${base}/ws/gateway`;
  }

  private generateRequestId(): string {
    this.requestSeq += 1;
    return `req_${Date.now().toString(36)}_${this.requestSeq}`;
  }

  private createWebError(
    message: string,
    code?: string,
    requestId?: string,
    retriable = false
  ): WebError {
    const error = new Error(message) as WebError;
    error.code = code;
    error.requestId = requestId;
    error.retriable = retriable;
    return error;
  }
}

export const webClient = new WebClient();