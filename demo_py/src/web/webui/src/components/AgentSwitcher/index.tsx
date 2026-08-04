import { AgentType, AGENT_INFO } from '../../types';
import { useSessionStore } from '../../stores';

interface AgentSwitcherProps {
  currentAgent: AgentType;
  onSwitch: (agentType: AgentType) => void;
}

export function AgentSwitcher({ currentAgent, onSwitch }: AgentSwitcherProps) {
  const { saCoreBackend } = useSessionStore();

  return (
    <div className="flex gap-1">
      {(Object.keys(AGENT_INFO) as AgentType[]).map((type) => {
        const info = AGENT_INFO[type];
        const isActive = type === currentAgent;
        // jiuwen_sa's kernel is config-driven (JIUWEN_AGENT_CORE_BACKEND);
        // show the runtime core (python/rust) so the operator knows which
        // kernel the tab is driving. Falls back to "ReAct" until fetched.
        let badge = info.badge;
        let badgeTone: 'default' | 'rust' | 'python' = 'default';
        if (type === 'jiuwen_sa') {
          if (saCoreBackend === 'rust') {
            badge = 'Rust core';
            badgeTone = 'rust';
          } else if (saCoreBackend === 'python') {
            badge = 'Python core';
            badgeTone = 'python';
          } else {
            badge = info.badge;
            badgeTone = 'default';
          }
        }
        const toneClass = {
          default: isActive ? 'bg-white text-accent' : 'bg-secondary text-muted',
          python: 'bg-emerald-500/20 text-emerald-300',
          rust: 'bg-orange-500/20 text-orange-300',
        }[badgeTone];
        return (
          <button
            key={type}
            onClick={() => onSwitch(type)}
            className={`px-3 py-1.5 rounded text-sm transition-all ${
              isActive
                ? 'bg-accent text-white font-semibold'
                : 'bg-border text-muted hover:bg-bg hover:text-text'
            }`}
          >
            {info.label}
            <span className={`inline-block px-1.5 py-0.5 ml-1 rounded text-xs font-medium ${toneClass}`}>
              {badge}
            </span>
          </button>
        );
      })}
    </div>
  );
}
