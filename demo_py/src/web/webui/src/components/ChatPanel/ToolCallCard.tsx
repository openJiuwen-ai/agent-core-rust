import { useState } from 'react';
import { StreamChunk } from '../../types';

interface ToolCallCardProps {
  chunk: StreamChunk;
}

const toolIcons: Record<string, string> = {
  bash: '🔧',
  execute_code: '💻',
  execute_cmd: '⌨️',
  browser_search: '🔍',
  browser_navigate: '🌐',
  browser_close: '🌐',
  skill_tool: '🛠️',
  skill: '🛠️',
};

export function ToolCallCard({ chunk }: ToolCallCardProps) {
  const [collapsed, setCollapsed] = useState(true);
  const toolName = chunk.toolName || '';
  const icon = toolIcons[toolName] || '🔧';

  const argsStr = chunk.arguments && Object.keys(chunk.arguments).length > 0
    ? JSON.stringify(chunk.arguments, null, 2)
    : '';

  // Format timestamp to HH:MM:SS
  const timeStr = chunk.timestamp
    ? new Date(chunk.timestamp).toLocaleTimeString('zh-CN', { hour12: false })
    : '';

  return (
    <div className="rounded-lg overflow-hidden border border-accent/30">
      <div
        className="flex items-center justify-between px-3 py-2 bg-accent/5 cursor-pointer hover:bg-accent/10 transition-colors"
        onClick={() => setCollapsed(!collapsed)}
      >
        <div className="flex items-center gap-2">
          <span className="text-sm">{icon}</span>
          <span className="text-accent font-semibold text-sm">Tool Call</span>
          <span className="text-text/70 text-sm font-mono">{toolName}</span>
          {argsStr && collapsed && (
            <span className="text-muted text-xs font-mono truncate max-w-[200px] ml-1">
              {argsStr.length > 60 ? argsStr.slice(0, 60).replace(/\n/g, ' ') + '...' : argsStr.replace(/\n/g, ' ')}
            </span>
          )}
        </div>
        <div className="flex items-center gap-3">
          <span className="text-muted text-xs mono">{timeStr}</span>
          <span className="text-muted text-xs">{collapsed ? '▼' : '▲'}</span>
        </div>
      </div>

      {!collapsed && argsStr && (
        <div className="px-3 py-2 bg-bg/50">
          <div className="text-muted text-xs mb-1">Arguments:</div>
          <pre className="whitespace-pre-wrap font-mono text-xs text-text/80 max-h-[200px] overflow-y-auto bg-bg rounded p-2">
            {argsStr.length > 2000 ? argsStr.slice(0, 2000) + '...' : argsStr}
          </pre>
        </div>
      )}
    </div>
  );
}