import { AgentType, AGENT_INFO } from '../../types';
import { useSessionStore } from '../../stores';

interface AgentSwitcherProps {
  currentAgent: AgentType;
  onSwitch: (agentType: AgentType) => void;
}

export function AgentSwitcher({ currentAgent, onSwitch }: AgentSwitcherProps) {
  const { saCoreBackend, navCoreBackend, pcCoreBackend } = useSessionStore();

  // The runtime core (python/rust) for each agent — fetched by App.tsx on
  // mount and on agent switch (see loadSaInfo/loadNavInfo/loadPcInfo). Falls
  // back to the static AGENT_INFO badge until fetched.
  const coreBackendFor = (type: AgentType): string | null => {
    if (type === 'jiuwen_sa') return saCoreBackend;
    if (type === 'jiuwen_nav') return navCoreBackend;
    if (type === 'jiuwen_pc') return pcCoreBackend;
    return null;
  };

  return (
    <div className="flex gap-1">
      {(Object.keys(AGENT_INFO) as AgentType[]).map((type) => {
        const info = AGENT_INFO[type];
        const isActive = type === currentAgent;
        // sa/nav/pc kernels are config-driven (JIUWEN_AGENT_CORE_BACKEND); show
        // the runtime core (python/rust) so the operator knows which kernel the
        // tab is driving. Falls back to "ReAct"/"Nav"/"PC" until fetched.
        let badge = info.badge;
        let badgeTone: 'default' | 'rust' | 'python' = 'default';
        const cb = coreBackendFor(type);
        if (cb === 'rust') {
          badge = 'Rust core';
          badgeTone = 'rust';
        } else if (cb === 'python') {
          badge = 'Python core';
          badgeTone = 'python';
        } else {
          badge = info.badge;
          badgeTone = 'default';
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
