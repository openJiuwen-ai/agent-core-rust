import { useState } from 'react';
import { StreamChunk } from '../../types';

interface ToolResultCardProps {
  chunk: StreamChunk;
}

export function ToolResultCard({ chunk }: ToolResultCardProps) {
  const [collapsed, setCollapsed] = useState(true);
  const toolName = chunk.toolName || '';
  const resultStr = chunk.result || '';
  const isSuccess = chunk.success !== false;

  const resultPreview = resultStr.length > 2000 ? resultStr.slice(0, 2000) + '...' : resultStr;

  // Format timestamp to HH:MM:SS
  const timeStr = chunk.timestamp
    ? new Date(chunk.timestamp).toLocaleTimeString('zh-CN', { hour12: false })
    : '';

  const badge = isSuccess
    ? <span className="px-2 py-0.5 bg-ok/20 text-ok rounded text-xs">Success</span>
    : <span className="px-2 py-0.5 bg-danger/20 text-danger rounded text-xs">Failed</span>;

  return (
    <div className={`rounded-lg overflow-hidden border ${isSuccess ? 'border-ok/30' : 'border-danger/30'}`}>
      <div
        className={`flex items-center justify-between px-3 py-2 cursor-pointer hover:bg-border/30 transition-colors ${isSuccess ? 'bg-ok/5' : 'bg-danger/5'}`}
        onClick={() => setCollapsed(!collapsed)}
      >
        <div className="flex items-center gap-2">
          <span className="text-sm">⎿</span>
          <span className={`font-semibold text-sm ${isSuccess ? 'text-ok/80' : 'text-danger/80'}`}>Tool Result</span>
          <span className="text-text/70 text-sm font-mono">{toolName}</span>
          {badge}
          {resultStr && collapsed && (
            <span className="text-muted text-xs font-mono truncate max-w-[200px] ml-1">
              {resultStr.length > 60 ? resultStr.slice(0, 60).replace(/\n/g, ' ') + '...' : resultStr.replace(/\n/g, ' ')}
            </span>
          )}
        </div>
        <div className="flex items-center gap-3">
          <span className="text-muted text-xs mono">{timeStr}</span>
          <span className="text-muted text-xs">{collapsed ? '▼' : '▲'}</span>
        </div>
      </div>

      {!collapsed && resultStr && (
        <div className={`px-3 py-2 ${isSuccess ? 'bg-ok/5' : 'bg-danger/5'}`}>
          <pre className="whitespace-pre-wrap font-mono text-xs max-h-[200px] overflow-y-auto bg-bg rounded p-2 text-text/80">
            {resultPreview}
          </pre>
        </div>
      )}
    </div>
  );
}