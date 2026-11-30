# webui: 左侧栏下半部分加测试用例面板（点击填入聊天框，不自动发送）

## Goal
在左侧栏（SessionSidebar）下半部分加一个"测试用例"面板。测试用例按
mcp / skill / a2a 等分组，每行一个用例。点击某用例 → 把该用例文本填入
聊天输入框（textarea），**不自动发送**（用户可编辑后按 Send）。

用户已确认：点击行为 = "只填入聊天框，不自动发送"。

## 代码现状（已读源码）
- `SessionSidebar/index.tsx`：左侧栏 `.nav`(flex column)。当前结构 = 标题行
  (New 按钮) + `flex-1 overflow-y-auto` 的 session 列表 + `<ResizeHandle/>`。
- `InputArea.tsx`：受控 textarea，`value` 是组件内部 `useState`。提交走
  `onSubmit(trimmed)`→ 父 `ChatPanel::handleSend`→ `onSendMessage`→
  `App::handleSendMessage`→ `sendMessage`(WebSocket)。
- `App.tsx`：`<SessionSidebar/>` 与 `<ChatPanel/>` 是兄弟，App 持有
  `handleSendMessage`。
- `chatStore.ts`：zustand，状态单源。已有 `isProcessing` 等字段。
- 样式约定（AgentSwitcher/SessionSidebar）：tailwind + 自定义色板
  `bg-secondary`/`bg-border`/`text-muted`/`text-accent`/`bg-accent` 等。

## 实现方案

### 1. 数据源：新文件 `src/data/testCases.ts`
```ts
export interface TestCase {
  label: string;      // 显示的短标签（行内）
  content: string;    // 填入聊天框的完整文本
}
export interface TestCaseGroup {
  group: string;      // 分组名：mcp / skill / a2a / …
  cases: TestCase[];
}
export const TEST_CASES: TestCaseGroup[] = [
  // 用户贴出的测试用例填这里；按分组组织
];
```
放独立文件：用户后续可直接编辑该文件增删用例，不动组件逻辑。

### 2. 跨组件状态：chatStore 加 `pendingInput` 字段
```ts
// ChatState 加：
pendingInput: string | null;
setPendingInput: (v: string | null) => void;
```
- 语义：一个"待填入输入框"的一次性信号。InputArea 消费后清空（设回 null）。
- 选 chatStore 而非 prop drilling：SessionSidebar 与 InputArea 隔两层
  （App→SessionSidebar / App→ChatPanel→InputArea），用 store 避免给 App/
  ChatPanel 加透传 prop，符合现有 zustand 单源模式。

### 3. InputArea 消费 `pendingInput`（填入，不发送）
`InputArea` 订阅 `pendingInput`，加 effect：
```ts
const pendingInput = useChatStore(s => s.pendingInput);
const setPendingInput = useChatStore(s => s.setPendingInput);
useEffect(() => {
  if (pendingInput != null && pendingInput !== '') {
    setValue(pendingInput);          // 填入 textarea（不触发 submit）
    setPendingInput(null);           // 一次性，清掉信号
    // 聚焦 + 移光标到末尾
    requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (el) { el.focus(); el.setSelectionRange(el.value.length, el.value.length); }
    });
  }
}, [pendingInput, setPendingInput]);
```
- 现有 `value` 的自适应高度 effect 会自动重算 textarea 高度。
- `isProcessing` 时也允许填入（仅设值不发送，安全）。

### 4. SessionSidebar 加下半部分测试用例面板
现有 `.nav` 是 flex column、session 列表是 `flex-1`。改成上下两区：
- 上区：session 列表，改成 `flex-1 min-h-0 overflow-y-auto`（占满剩余，可滚动）。
- 下区：新 `<TestCasesPanel/>`，固定高度或 max-h + 自己滚动。

`TestCasesPanel`（放 SessionSidebar 同目录或 components/TestCasesPanel/）：
- 订阅 `setPendingInput`；点击用例 → `setPendingInput(case.content)`。
- 渲染分组：每组一个折叠/可展开标题（`mcp`/`skill`/`a2a`）+ 该组用例列表。
  每行一个用例，按钮样式（hover 高亮、cursor-pointer），`title={case.content}`
  悬停显示完整文本。
- 可加一个"测试用例"标题 + 折叠整个面板的开关（默认展开）。

### 5. 样式
复用现有色板：分组标题 `text-muted text-xs uppercase`；用例行
`bg-border hover:bg-border/80 rounded px-2 py-1 text-sm truncate`；
与 session 卡片视觉一致。

## 改动文件清单
| 文件 | 类型 | 内容 |
|---|---|---|
| `webui/src/data/testCases.ts` | 新 | TEST_CASES 数据（用户贴的用例）+ 类型 |
| `webui/src/stores/chatStore.ts` | 改 | 加 `pendingInput` + `setPendingInput` |
| `webui/src/components/ChatPanel/InputArea.tsx` | 改 | 订阅+消费 pendingInput（填入不发送） |
| `webui/src/components/SessionSidebar/index.tsx` | 改 | session 列表改上区 + 下区挂 TestCasesPanel |
| `webui/src/components/SessionSidebar/TestCasesPanel.tsx`（或 components/TestCasesPanel/index.tsx） | 新 | 分组渲染 + 点击 setPendingInput |

## 验证
1. `cd demo_py/src/web/webui && npm run build`（tsc + vite build 0 error）。
2. 手动：启动 webui，点一个 mcp 用例 → textarea 出现该文本且不发送；
   可编辑后按 Send 正常发送；切换分组/用例互不影响。
3. session 列表仍可滚动、ResizeHandle 仍工作。

## 待用户提供
**测试用例内容**：用户选了"我现在就贴测试用例"。拿到用例文本（最好带分组标记，
如 `[mcp] 用例文本`）后，我填进 `testCases.ts` 的 TEST_CASES。
