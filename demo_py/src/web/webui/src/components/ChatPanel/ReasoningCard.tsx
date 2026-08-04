import { useState } from 'react';
import { StreamChunk } from '../../types';

interface ReasoningCardProps {
  chunk: StreamChunk;
}

export function ReasoningCard({ chunk }: ReasoningCardProps) {
  const [collapsed, setCollapsed] = useState(true);
  const content = chunk.content || '';

  // Format timestamp to HH:MM:SS
  const timeStr = chunk.timestamp
    ? new Date(chunk.timestamp).toLocaleTimeString('zh-CN', { hour12: false })
    : '';

  return (
    <div className="rounded-lg overflow-hidden border border-border/50">
      <div
        className="flex items-center justify-between px-3 py-2 bg-secondary/50 cursor-pointer hover:bg-secondary transition-colors"
        onClick={() => setCollapsed(!collapsed)}
      >
        <div className="flex items-center gap-2">
          <span className="text-sm">💭</span>
          <span className="text-muted font-semibold text-sm">Reasoning</span>
          {content && collapsed && (
            <span className="text-muted/70 text-xs font-mono truncate max-w-[250px] ml-1">
              {content.length > 80 ? content.slice(0, 80) + '...' : content.replace(/\n/g, ' ')}
            </span>
          )}
        </div>
        <div className="flex items-center gap-3">
          <span className="text-muted text-xs mono">{timeStr}</span>
          <span className="text-muted text-xs">{collapsed ? '▼' : '▲'}</span>
        </div>
      </div>

      {!collapsed && content && (
        <div className="px-3 py-2 bg-bg/50">
          <pre className="whitespace-pre-wrap font-mono text-xs text-muted max-h-[150px] overflow-y-auto bg-bg rounded p-2">
            {content.length > 2000 ? content.slice(0, 2000) + '...' : content}
          </pre>
        </div>
      )}
    </div>
  );
}