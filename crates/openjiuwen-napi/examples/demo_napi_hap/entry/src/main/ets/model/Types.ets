// Chat message + stream chunk types and parsing.
//
// The NAPI `agentStream(agentId, inputsJson, convId?, onChunk)` callback invokes
// `onChunk(type: string, payloadJson: string)` on the ArkTS main thread for
// each OutputSchema chunk the ReAct loop emits (see
// openjiuwen-core session/stream.rs + single_agent/react_agent.rs).
//
// Frame types (type_ values) the ReAct path produces:
//   llm_output      — per-token assistant text,  payload.content
//   llm_reasoning   — reasoning-model thinking, payload.content
//   tool_call       — agent invokes a tool,     payload.tool_name/tool_args/tool_call_id
//   tool_result     — tool returned,            payload.tool_name/tool_result/tool_args/tool_call_id
//   answer          — final complete answer,    payload.output
//   error           — LLM/max-iter failure,      payload.output
//   llm_usage       — token usage,              payload.{total_tokens,...}  (ignored here)
//   stream_end      — NAPI terminal frame,      payload {}                   (napi_agent_stream.rs)

export type ChatRole = 'user' | 'assistant';

export interface ChatMessage {
  role: ChatRole;
  text: string;
  streaming: boolean;   // assistant bubble still receiving chunks
  ts: number;           // timestamp for ForEach keyGenerator + ordering
  // Optional reasoning/tool trace shown in a collapsible region above the text.
  trace: ChatTraceItem[];
}

export interface ChatTraceItem {
  kind: 'reasoning' | 'tool_call' | 'tool_result';
  text: string;   // human-readable summary (raw JSON for tool args/result)
}

// What onChunk should do with a frame. Parsed out of (type, payloadJson) by
// `parseChunk`. The Chat page applies it to the last assistant bubble.
export type ChunkMode = 'append' | 'replace' | 'error' | 'end' | 'ignore';

export interface ParsedChunk {
  mode: ChunkMode;
  text: string;         // the text to append/replace/display (for end/ignore = '')
  trace: ChatTraceItem | null;  // a reasoning/tool item to push into trace, if any
}

// Parse a stream chunk frame into how the UI should apply it.
//
// ArkTS strict typing: JSON.parse returns Record<string, Object>; access fields
// with `typeof` guards (no `any`). Lenient — bad JSON → ignore.
export function parseChunk(type_: string, payloadJson: string): ParsedChunk {
  let obj: Record<string, Object> = {};
  if (payloadJson.length > 0) {
    try {
      obj = JSON.parse(payloadJson) as Record<string, Object>;
    } catch (_e) {
      // malformed payload — ignore this frame
      return { mode: 'ignore', text: '', trace: null };
    }
  }

  switch (type_) {
    case 'llm_output': {
      const c = obj['content'];
      return { mode: 'append', text: typeof c === 'string' ? c : '', trace: null };
    }
    case 'llm_reasoning': {
      const c = obj['content'];
      return {
        mode: 'ignore',
        text: '',
        trace: { kind: 'reasoning', text: typeof c === 'string' ? c : '' },
      };
    }
    case 'tool_call': {
      const name = obj['tool_name'];
      const args = obj['tool_args'];
      const nameStr = typeof name === 'string' ? name : '(unknown tool)';
      const argsStr = args !== undefined ? JSON.stringify(args) : '';
      return {
        mode: 'ignore',
        text: '',
        trace: { kind: 'tool_call', text: `调用工具 ${nameStr}${argsStr.length > 0 ? '\n参数: ' + argsStr : ''}` },
      };
    }
    case 'tool_result': {
      const name = obj['tool_name'];
      const result = obj['tool_result'];
      const nameStr = typeof name === 'string' ? name : '(unknown tool)';
      const resultStr = result !== undefined ? JSON.stringify(result) : '';
      return {
        mode: 'ignore',
        text: '',
        trace: { kind: 'tool_result', text: `工具 ${nameStr} 返回${resultStr.length > 0 ? '\n' + resultStr : ''}` },
      };
    }
    case 'answer': {
      const o = obj['output'];
      return { mode: 'replace', text: typeof o === 'string' ? o : '', trace: null };
    }
    case 'error': {
      const o = obj['output'];
      return { mode: 'error', text: typeof o === 'string' ? o : '(unknown error)', trace: null };
    }
    case 'stream_end': {
      return { mode: 'end', text: '', trace: null };
    }
    default: {
      // llm_usage / trace / custom / anything unknown — ignore.
      return { mode: 'ignore', text: '', trace: null };
    }
  }
}
