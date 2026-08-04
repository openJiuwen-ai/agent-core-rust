import { useState } from 'react';
import { StreamChunk } from '../../types';

interface StatsCardProps {
  chunk: StreamChunk;
}

export function StatsCard({ chunk }: StatsCardProps) {
  const [collapsed, setCollapsed] = useState(true);
  const stats = chunk.stats;
  if (!stats) return null;

  const timeStr = chunk.timestamp
    ? new Date(chunk.timestamp).toLocaleTimeString('zh-CN', { hour12: false })
    : '';

  const duration = stats.elapsedSeconds >= 60
    ? `${Math.floor(stats.elapsedSeconds / 60)}m ${Math.round(stats.elapsedSeconds % 60)}s`
    : `${stats.elapsedSeconds}s`;

  return (
    <div className="rounded-lg overflow-hidden border border-border/60">
      <div
        className="flex items-center justify-between px-3 py-2 bg-secondary/50 cursor-pointer hover:bg-secondary transition-colors"
        onClick={() => setCollapsed(!collapsed)}
      >
        <div className="flex items-center gap-2">
          <span className="text-sm">📊</span>
          <span className="text-muted font-semibold text-sm">Task Summary</span>
          <span className="text-muted/70 text-xs">
            {stats.modelCalls} calls · {stats.toolCalls} tools · {duration}
          </span>
        </div>
        <div className="flex items-center gap-3">
          <span className="text-muted text-xs mono">{timeStr}</span>
          <span className="text-muted text-xs">{collapsed ? '▼' : '▲'}</span>
        </div>
      </div>

      {!collapsed && (
        <div className="px-3 py-3 bg-bg/50">
          <div className="grid grid-cols-3 gap-x-6 gap-y-2 text-sm">
            <div>
              <div className="text-muted text-xs">Model Calls</div>
              <div className="text-text font-semibold">{stats.modelCalls}</div>
            </div>
            <div>
              <div className="text-muted text-xs">Tool Calls</div>
              <div className="text-text font-semibold">{stats.toolCalls}</div>
            </div>
            <div>
              <div className="text-muted text-xs">Duration</div>
              <div className="text-text font-semibold">{duration}</div>
            </div>
            <div>
              <div className="text-muted text-xs">Input Tokens</div>
              <div className="text-text font-semibold">{stats.inputTokens.toLocaleString()}</div>
            </div>
            <div>
              <div className="text-muted text-xs">Output Tokens</div>
              <div className="text-text font-semibold">{stats.outputTokens.toLocaleString()}</div>
            </div>
            <div>
              <div className="text-muted text-xs">Total Tokens</div>
              <div className="text-accent font-semibold">{stats.totalTokens.toLocaleString()}</div>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}