import { useChatStore, useSessionStore } from '../../stores';
import { AGENT_INFO } from '../../types';

export function StatusBar() {
  const { isProcessing, isThinking } = useChatStore();
  const { currentAgentType, saCoreBackend } = useSessionStore();

  // Show which core the jiuwen_sa service runs on (python/rust), fetched via
  // /api/sa_info. Only meaningful for the SA agent.
  let coreBadge: React.ReactNode = null;
  if (currentAgentType === 'jiuwen_sa') {
    // jiuwen_sa's kernel is config-driven (JIUWEN_AGENT_CORE_BACKEND); the
    // backend reads it via /api/sa_info. Show python/rust so the operator
    // knows which kernel the current tab is driving.
    const label =
      saCoreBackend === 'rust' ? 'Core: Rust' :
      saCoreBackend === 'python' ? 'Core: Python' :
      'Core: …';
    const tone =
      saCoreBackend === 'rust' ? 'text-orange-400' :
      saCoreBackend === 'python' ? 'text-emerald-400' :
      'text-muted';
    coreBadge = (
      <span className={`text-sm font-medium ${tone}`}>
        {label}
      </span>
    );
  }

  return (
    <div className="flex items-center justify-between px-4 py-2 bg-secondary border-t border-border">
      <div className="flex items-center gap-3">
        {isProcessing && (
          <div className="flex items-center gap-2 text-sm text-accent">
            <div className="w-3 h-3 border-2 border-border border-t-accent rounded-full animate-spin" />
            {isThinking ? 'Thinking...' : 'Processing...'}
          </div>
        )}
        {!isProcessing && (
          <div className="text-sm text-muted">Ready</div>
        )}
        {coreBadge}
      </div>
      <div className="text-sm text-muted">
        Agent: {AGENT_INFO[currentAgentType].label}
      </div>
    </div>
  );
}
