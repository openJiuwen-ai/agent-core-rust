export type AgentType = 'jiuwen_sa' | 'jiuwen_nav' | 'jiuwen_pc';

export interface Message {
  id: string;
  role: 'user' | 'assistant' | 'system';
  content: string;
  timestamp: string;
  isStreaming?: boolean;
}

// Ordered stream chunk types - each event from backend becomes a StreamChunk
export type StreamChunkType = 'reasoning' | 'tool_call' | 'tool_result' | 'stream_output' | 'task_stats';

export interface TaskStats {
  modelCalls: number;
  toolCalls: number;
  elapsedSeconds: number;
  inputTokens: number;
  outputTokens: number;
  totalTokens: number;
}

export interface StreamChunk {
  id: string;
  type: StreamChunkType;
  timestamp: string;
  isStreaming?: boolean;
  // tool_call fields
  toolName?: string;
  toolCallId?: string;
  arguments?: Record<string, unknown>;
  // tool_result fields
  result?: string;
  success?: boolean;
  // reasoning / stream_output fields
  content?: string;
  // task_stats fields
  stats?: TaskStats;
}

export interface Session {
  session_id: string;
  name?: string;
  agent_type: AgentType;
  created_at: string;
  updated_at: string;
  message_count: number;
}

export interface ConnectionAckPayload {
  session_id?: string;
  model?: string;
  base_url?: string;
  agent_type?: AgentType;
  tools?: string[];
}

export type WebConnectionState = 'idle' | 'connecting' | 'ready' | 'reconnecting' | 'closed';

export interface WebError extends Error {
  code?: string;
  requestId?: string;
  retriable?: boolean;
}

export interface WsRequest {
  type: 'req';
  id: string;
  method: string;
  params: Record<string, unknown>;
}

export interface WsResponse {
  type: 'res';
  id: string;
  ok: boolean;
  payload?: Record<string, unknown>;
  error?: string;
  code?: string;
}

export interface WsEvent {
  type: 'event';
  event: string;
  payload: Record<string, unknown>;
}

export interface WebRequestOptions {
  timeoutMs?: number;
  signal?: AbortSignal;
}

export interface WebConnectOptions {
  sessionId?: string;
  agentType?: AgentType;
}

export const AGENT_INFO: Record<AgentType, { label: string; badge: string }> = {
  jiuwen_sa: { label: 'Jiuwen-SA', badge: 'ReAct' },
  jiuwen_nav: { label: 'Jiuwen-Nav', badge: 'Nav' },
  jiuwen_pc: { label: 'Jiuwen-PC', badge: 'PC' },
};

// Agent short names for session ID generation (with hyphens)
export const AGENT_SHORT_NAMES: Record<AgentType, string> = {
  jiuwen_sa: 'jiuwen-sa',
  jiuwen_nav: 'jiuwen-nav',
  jiuwen_pc: 'jiuwen-pc',
};

/** Generate session ID in format: agent名-yyyymmdd-hhmmss, with dedup sequence number */
export function generateSessionId(agentType: AgentType, existingIds: string[]): string {
  const shortName = AGENT_SHORT_NAMES[agentType];
  const now = new Date();
  const yyyymmdd = `${now.getFullYear()}${String(now.getMonth() + 1).padStart(2, '0')}${String(now.getDate()).padStart(2, '0')}`;
  const hhmmss = `${String(now.getHours()).padStart(2, '0')}${String(now.getMinutes()).padStart(2, '0')}${String(now.getSeconds()).padStart(2, '0')}`;
  const baseId = `${shortName}-${yyyymmdd}-${hhmmss}`;
  if (!existingIds.includes(baseId)) return baseId;
  // Dedup: append sequence number
  let seq = 1;
  while (existingIds.includes(`${baseId}-${seq}`)) seq++;
  return `${baseId}-${seq}`;
}