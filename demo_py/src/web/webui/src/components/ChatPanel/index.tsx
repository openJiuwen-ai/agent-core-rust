import { useRef, useEffect, useCallback, useState, useMemo } from 'react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { useChatStore } from '../../stores';
import { StreamChunk, Message } from '../../types';
import { ToolCallCard } from './ToolCallCard';
import { ToolResultCard } from './ToolResultCard';
import { ReasoningCard } from './ReasoningCard';
import { StatsCard } from './StatsCard';
import { InputArea } from './InputArea';
import { ThinkingIndicator } from './ThinkingIndicator';

// Unified timeline item - can be a Message or a StreamChunk
type TimelineItem =
  | { kind: 'message'; data: Message }
  | { kind: 'chunk'; data: StreamChunk };

function StreamChunkCard({ chunk }: { chunk: StreamChunk }) {
  switch (chunk.type) {
    case 'tool_call':
      return <ToolCallCard chunk={chunk} />;
    case 'tool_result':
      return <ToolResultCard chunk={chunk} />;
    case 'reasoning':
      return <ReasoningCard chunk={chunk} />;
    case 'stream_output':
      return <StreamOutputCard chunk={chunk} />;
    case 'task_stats':
      return <StatsCard chunk={chunk} />;
    default:
      return null;
  }
}

function StreamOutputCard({ chunk }: { chunk: StreamChunk }) {
  const content = chunk.content || '';
  return (
    <div className="flex justify-start">
      <div className="px-4 py-3 bg-secondary border border-border rounded-2xl max-w-[85%]">
        <div className="prose prose-invert prose-sm max-w-none">
          <ReactMarkdown remarkPlugins={[remarkGfm]}>
            {content}
          </ReactMarkdown>
        </div>
        {chunk.isStreaming && (
          <span className="inline-block w-2 h-4 bg-accent animate-pulse ml-1" />
        )}
      </div>
    </div>
  );
}

function MessageCard({ message }: { message: Message }) {
  if (message.role === 'system') {
    return (
      <div className="flex justify-center">
        <div className="px-4 py-2 bg-secondary rounded-lg text-muted text-sm max-w-[90%] text-center">
          {message.content}
        </div>
      </div>
    );
  }

  if (message.role === 'user') {
    return (
      <div className="flex justify-end">
        <div className="px-4 py-3 bg-border rounded-2xl max-w-[80%] text-text">
          {message.content}
        </div>
      </div>
    );
  }

  // assistant message (legacy fallback, shouldn't happen with new stream_output approach)
  return (
    <div className="flex justify-start">
      <div className="px-4 py-3 bg-secondary border border-border rounded-2xl max-w-[85%]">
        <div className="prose prose-invert prose-sm max-w-none">
          <ReactMarkdown remarkPlugins={[remarkGfm]}>
            {message.content || ''}
          </ReactMarkdown>
        </div>
        {message.isStreaming && (
          <span className="inline-block w-2 h-4 bg-accent animate-pulse ml-1" />
        )}
      </div>
    </div>
  );
}

interface ChatPanelProps {
  onSendMessage: (content: string) => void;
  onStop: () => void;
  welcomeMessage: string;
}

export function ChatPanel({ onSendMessage, onStop, welcomeMessage }: ChatPanelProps) {
  const messages = useChatStore((s) => s.messages);
  const streamChunks = useChatStore((s) => s.streamChunks);
  const isThinking = useChatStore((s) => s.isThinking);
  const isProcessing = useChatStore((s) => s.isProcessing);
  const scrollRef = useRef<HTMLDivElement>(null);
  const [userScrolledUp, setUserScrolledUp] = useState(false);

  // Merge messages + streamChunks into a single timeline sorted by timestamp
  const timeline = useMemo<TimelineItem[]>(() => {
    const items: TimelineItem[] = [];
    for (const msg of messages) {
      items.push({ kind: 'message', data: msg });
    }
    for (const chunk of streamChunks) {
      items.push({ kind: 'chunk', data: chunk });
    }
    items.sort((a, b) => {
      const ta = a.kind === 'message' ? a.data.timestamp : a.data.timestamp;
      const tb = b.kind === 'message' ? b.data.timestamp : b.data.timestamp;
      return ta.localeCompare(tb);
    });
    return items;
  }, [messages, streamChunks]);

  const handleScroll = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
    setUserScrolledUp(!atBottom);
  }, []);

  useEffect(() => {
    if (!userScrolledUp && scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [timeline.length, isThinking, userScrolledUp]);

  const handleSend = useCallback((content: string) => {
    onSendMessage(content);
    setUserScrolledUp(false);
    if (scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [onSendMessage]);

  const hasContent = timeline.length > 0;

  return (
    <div className="flex flex-col h-full">
      <div
        ref={scrollRef}
        className="flex-1 overflow-y-auto px-4 py-3"
        onScroll={handleScroll}
      >
        {!hasContent && (
          <div className="flex items-center justify-center h-full">
            <div className="text-center">
              <div className="text-accent text-lg font-semibold mb-2">
                {welcomeMessage}
              </div>
              <div className="text-muted text-sm">
                Type a message to start chatting
              </div>
            </div>
          </div>
        )}

        {hasContent && (
          <div className="flex flex-col gap-2">
            {timeline.map((item) => {
              if (item.kind === 'message') {
                return <MessageCard key={item.data.id} message={item.data} />;
              }
              return <StreamChunkCard key={item.data.id} chunk={item.data} />;
            })}
            {isThinking && <ThinkingIndicator />}
          </div>
        )}
      </div>

      <div className="px-3 pb-3">
        <InputArea onSubmit={handleSend} onStop={onStop} isProcessing={isProcessing} />
      </div>
    </div>
  );
}