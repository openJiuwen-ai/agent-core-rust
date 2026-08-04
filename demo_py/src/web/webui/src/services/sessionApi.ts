/** REST API wrapper for session persistence (backend ~/.jiuwen_agents/sessions/). */

import { Message, StreamChunk, Session } from '../types';

const API_BASE = '/api';

export async function listSessions(agentType?: string): Promise<Session[]> {
  const params = agentType ? `?agent_type=${agentType}` : '';
  const res = await fetch(`${API_BASE}/sessions${params}`);
  if (!res.ok) throw new Error(`listSessions failed: ${res.status}`);
  const data = await res.json();
  return data.sessions || [];
}

export async function getSessionData(sessionId: string): Promise<{ messages: Message[]; streamChunks: StreamChunk[] } | null> {
  const res = await fetch(`${API_BASE}/sessions/${sessionId}`);
  if (!res.ok) throw new Error(`getSessionData failed: ${res.status}`);
  const data = await res.json();
  if (data.status === 'not_found') return null;
  return {
    messages: data.messages || [],
    streamChunks: data.streamChunks || [],
  };
}

export async function saveSessionData(
  sessionId: string,
  agentType: string,
  messages: Message[],
  streamChunks: StreamChunk[],
  messageCount: number,
  createdAt?: string,
): Promise<void> {
  const res = await fetch(`${API_BASE}/sessions/${sessionId}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      session_id: sessionId,
      agent_type: agentType,
      messages,
      streamChunks,
      message_count: messageCount,
      created_at: createdAt,
    }),
  });
  if (!res.ok) throw new Error(`saveSessionData failed: ${res.status}`);
}

export async function deleteSessionData(sessionId: string): Promise<void> {
  const res = await fetch(`${API_BASE}/sessions/${sessionId}`, {
    method: 'DELETE',
  });
  if (!res.ok) throw new Error(`deleteSessionData failed: ${res.status}`);
}