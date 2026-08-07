import { useChatStore, useSessionStore } from '../../stores';
import { AGENT_INFO, AgentType } from '../../types';

export function StatusBar() {
  const { isProcessing, isThinking } = useChatStore();
  const { currentAgentType, saCoreBackend, navCoreBackend, pcCoreBackend } = useSessionStore();

  // Show which core the current agent runs on (python/rust). sa/nav/pc are all
  // config-driven (JIUWEN_AGENT_CORE_BACKEND) — each is fetched via its
  // /api/{sa,nav,pc}_info probe (the rust A2A server mounts GET /health).
  const coreBackendFor = (type: AgentType): string | null => {
    if (type === 'jiuwen_sa') return saCoreBackend;
    if (type === 'jiuwen_nav') return navCoreBackend;
    if (type === 'jiuwen_pc') return pcCoreBackend;
    return null;
  };
  let coreBadge: React.ReactNode = null;
  {
    const cb = coreBackendFor(currentAgentType);
    const label =
      cb === 'rust' ? 'Core: Rust' :
      cb === 'python' ? 'Core: Python' :
      'Core: …';
    const tone =
      cb === 'rust' ? 'text-orange-400' :
      cb === 'python' ? 'text-emerald-400' :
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
