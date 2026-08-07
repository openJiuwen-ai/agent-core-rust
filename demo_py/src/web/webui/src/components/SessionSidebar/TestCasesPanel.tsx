import { useCallback, useState } from 'react';
import { useChatStore } from '../../stores';
import { TEST_CASES } from '../../data/testCases';

/**
 * 测试用例面板 —— 渲染在左侧栏下半部分。按 MCP / SKILL / A2A / 其他 分组，
 * 每行一个用例。点击用例 → 把 content 填入聊天输入框（不自动发送，用户可
 * 再编辑后按 Send）。分组可折叠；整个面板可折叠。
 */
export function TestCasesPanel() {
  const setPendingInput = useChatStore((s) => s.setPendingInput);
  const [collapsed, setCollapsed] = useState(false);
  // Per-group collapse state; default all expanded.
  const [groupState, setGroupState] = useState<Record<string, boolean>>({});

  const handleClick = useCallback((content: string) => {
    setPendingInput(content);
  }, [setPendingInput]);

  const toggleGroup = useCallback((group: string) => {
    setGroupState((s) => ({ ...s, [group]: !s[group] }));
  }, []);

  return (
    <div
      className="border-t-2 border-white/80 pt-2 flex flex-col min-h-0 max-h-[45%] flex-shrink overflow-hidden"
      style={{ backgroundColor: '#13203a' }}
    >
      <button
        onClick={() => setCollapsed((c) => !c)}
        className="flex items-center justify-between w-full text-accent text-sm font-semibold mb-1 hover:opacity-80 transition-opacity flex-shrink-0"
        title={collapsed ? '展开测试用例' : '收起测试用例'}
      >
        <span>测试用例</span>
        <span className="text-xs text-muted">{collapsed ? '▸' : '▾'}</span>
      </button>

      {!collapsed && (
        <div className="flex-1 min-h-0 overflow-y-auto pr-1 -mr-1 space-y-2">
          {TEST_CASES.map((g) => {
            const isGroupCollapsed = groupState[g.group];
            return (
              <div key={g.group}>
                <button
                  onClick={() => toggleGroup(g.group)}
                  className="flex items-center justify-between w-full text-muted text-xs uppercase tracking-wide py-1 hover:text-text transition-colors"
                  title={isGroupCollapsed ? `展开 ${g.group}` : `收起 ${g.group}`}
                >
                  <span>{g.group}</span>
                  <span className="text-[10px]">{isGroupCollapsed ? '▸' : '▾'} ({g.cases.length})</span>
                </button>
                {!isGroupCollapsed && (
                  <div className="flex flex-col gap-1">
                    {g.cases.map((tc, idx) => (
                      <button
                        key={idx}
                        onClick={() => handleClick(tc)}
                        title={tc}
                        className="text-left text-sm text-text bg-border/60 hover:bg-border hover:border-accent/60 border border-transparent rounded px-2 py-1.5 truncate transition-all cursor-pointer"
                      >
                        {tc}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
