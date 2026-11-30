#!/usr/bin/env bash
# openjiuwen-core 架构依赖检查辅助扫描（评审可复跑）
# 架构约束唯一权威正文：docs/architecture/ARCHITECTURE.zh.md
# 过线标准：PROD 零命中；TEST 命中须在架构文档“测试代码记录项”中登记。
# 用法：bash .claude/skills/openjiuwen-core-rule-check/check.sh
# 口径：本脚本剥"行首 //"注释但不截断 #[cfg(test)]（保留 TEST 计数）——是粗口径的
#       折中；**权威口径是机器门禁** tests/arch_*.rs（剥注释 + 首个 #[cfg(test)] 截断）。
set -u
cd "${JIUWEN_CORE_HOME:-$HOME/code/jiuwen-core}/crates/core/src" 2>/dev/null ||
  { echo "ERR: 找不到 jiuwen-core/crates/core/src（可设 JIUWEN_CORE_HOME 指定仓库路径）"; exit 1; }

# 判定 file 的第 line 行是否处于 #[cfg(test)] 门控内
gate() {
  awk -v n="$2" 'NR<=n && /#\[cfg\(test\)\]/{t=NR} END{print (t && t<n)?"TEST":"PROD"}' "$1"
}

# show 断言名 pattern 目录/文件...
# 可选环境变量 XRE：命中行先经 `grep -vE "$XRE"` 过滤（用于"除名 / 白名单"判据，
# 例：断言三 的成文例外文件、断言六 的 agent_base 两型白名单）。
show() {
  local name="$1" pat="$2"; shift 2
  local prod=0 test=0 out g
  # -- 使 pattern 不被当作选项；缺文件的目录/文件由 grep 记 stderr 并不影响计数
  out=$(grep -rHnE -- "$pat" "$@" 2>/dev/null | grep -vE '^[^:]+:[0-9]+:[[:space:]]*//')
  if [ -n "${XRE:-}" ] && [ -n "$out" ]; then
    out=$(printf '%s\n' "$out" | grep -vE -- "$XRE" || true)
  fi
  if [ -n "$out" ]; then
    while IFS=: read -r f l rest; do
      [ -f "$f" ] || continue
      g=$(gate "$f" "$l")
      if [ "$g" = "PROD" ]; then prod=$((prod + 1)); else test=$((test + 1)); fi
      printf '  %s %s:%s%s\n' "$g" "$f" "$l" "$rest"
    done <<< "$out"
  fi
  printf '  —— %s：PROD=%d TEST=%d\n\n' "$name" "$prod" "$test"
}

# ---- 2026-10-08 修订（两轮）：
#   ① 目录名 context_engine → context（改名 c1d2e1c），全书旧名归零；
#   ② graph 定第 3 层、workflow 定第 4 层；旧名 global_tool_registry /
#      global_model_registry 仍为 lib.rs re-export 的活路径，两个名字都列；
#   ③ 第二轮：operator 定第 3 层、sys_operation / plugin 定第 1 层；
#      #8/#9/#10 三条存量边全部收编（架构文档“明确允许的例外”），断言三除名、断言六加白名单，
#      新增断言十五（controller 层界，配套 tests/arch_controller_layers.rs）。
# ---- 2026-10-10 修订（E 批 54a5746）：
#   新增断言十六（react_agent 不得命名 duplexagent，文件级除名
#   react_agent/rail/mod.rs）——补齐第 4 层带内【反向】边此前的门禁空白；
#   配套 tests/arch_multi_agent_layers.rs::react_agent_must_not_name_duplexagent。
# ---- 2026-10-11 修订（规则二第二轮）：
#   新增断言十七（react_agent 不得命名 remote_agent_access）——规则二的消费方
#   由 {duplexagent, react_agent} 收窄为 {duplexagent, runner/server_adapter}；
#   配套 tests/arch_multi_agent_layers.rs::react_agent_must_not_name_remote_agent_access。
# ---- 2026-11-01 修订（agent 基础能力抽取 C01–C08）：
#   模块改名/拆分：原 agent 实现模块 → react_agent（C05）+ 底座 agent_base（C04）
#   + controller_agent（C03）+ skills 独立第 1 层（C03b）；成对例外由
#   controller↔react_agent（四型）收窄为 controller↔agent_base（两型：
#   AgentCard / BaseAbilityManager）。断言六/十五加禁 react_agent / controller_agent；
#   新增断言十八（duplexagent 不得命名两个 agent 实现模块，注册表三拆的核心验收线），
#   配套 tests/arch_agent_base_layers.rs::duplexagent_must_not_name_agent_impl_modules。

echo "== 断言一 第1层(tools/models/store/sys_operation/plugin/skills)不得依赖第2层及以上"
show 断言一 \
  'crate::(session|context|controller|graph|operator|workflow|react_agent|agent_base|duplexagent|runner|a2a|remote_agent_access|global_(tool|resource)_registry|multi_agent_bridge|memory)' \
  models models.rs tools tools.rs store store.rs sys_operation plugin skills

echo "== 断言二 第2层(session/context)不得依赖第3层及以上（controller/graph/operator 均为第3层）"
show 断言二 \
  'crate::(controller|graph|operator|workflow|react_agent|agent_base|duplexagent|runner|a2a|remote_agent_access|global_(tool|resource)_registry)' \
  session context

echo "== 断言三 agent编排层(duplexagent/react_agent)不得直连 a2a（须经 remote_agent_access，规则二）"
echo "   （例外文件及允许的 A2A 面见架构文档“明确允许的例外”）"
XRE='duplexagent/(remote_a2a_stream_bridge\.rs|delegation/(remote_a2a_progress_event_parser|remote_agent_delegation_rail)\.rs)' \
  show 断言三 'crate::a2a' duplexagent react_agent agent_base controller_agent agents.rs
echo "   断言三·边界：例外文件只许 client 面（a2a::client / a2a::common / 顶层 client 别名）"
show 断言三-边界 'crate::a2a::(server|server_message_convert_util)' \
  duplexagent/remote_a2a_stream_bridge.rs \
  duplexagent/delegation/remote_a2a_progress_event_parser.rs \
  duplexagent/delegation/remote_agent_delegation_rail.rs

echo "== 断言四 session/基建层不得读进程级端口（规则三/四）"
show 断言四 'crate::global_(tool|resource)_registry|crate::multi_agent_bridge' \
  session context models models.rs tools tools.rs store store.rs sys_operation plugin skills

echo "== 断言五 a2a/client 不得反向依赖 a2a/server 或第4层及以上"
show 断言五 \
  'crate::a2a::server|crate::(runner|duplexagent|react_agent|agent_base|controller|context|session|workflow|operator|remote_agent_access)' \
  a2a/client

echo "== 断言六 第3层controller不得依赖同层(graph/operator)与第4层及以上"
echo "   （唯一例外：架构文档“明确允许的例外”登记的两型成对边 BaseAbilityManager / AgentCard）"
show 断言六 \
  'crate::(graph|operator|react_agent|controller_agent|duplexagent|multi_agent|workflow|agents|runner|a2a|remote_agent_access|global_(tool|resource|model)_registry|multi_agent_bridge)' \
  controller
XRE='BaseAbilityManager|AgentCard' \
  show 断言六-白名单 'crate::agent_base' controller

echo "== 断言七 端口/原语模块自身不得上行"
echo "-- global_resource_registry.rs（读端口族；旧名 re-export 在 lib.rs）"
echo "   合法依赖：common（+ tools::Tool / models::Model 两个视图类型）/ 测试内 session 类型 / 自身；"
echo "   禁止：multi_agent / runner / duplexagent / controller / workflow / graph / operator / a2a /"
echo "   remote_agent_access / context / memory / sys_operation / plugin / jiuwen_；"
echo "   agent_base 仅 AgentCard / AgentFactory / BaseAgent 三型合法（D9 例外，"
echo "   白名单由机器门禁 arch_multi_agent_layers.rs::port_must_not_depend_on_upper_layers 判定，"
echo "   本 grep 不重复实现）"
show 断言七-端口 \
  'crate::(multi_agent|runner|duplexagent|controller|workflow|graph|operator|a2a::|remote_agent_access|context|memory|sys_operation|plugin|jiuwen_)' \
  global_resource_registry.rs
echo "-- remote_agent_access（旁路端口；合法依赖仅 common + a2a/client 与 a2a/common 共用面）"
show 断言七-旁路 \
  'crate::a2a::server|crate::(runner|duplexagent|react_agent|agent_base|controller|context|session|workflow|tools|models|store|operator|global_(tool|resource)_registry)' \
  remote_agent_access
echo "-- common（第0层；不得依赖任何同仓模块）"
show 断言七-common \
  'crate::(session|context|controller|graph|operator|workflow|react_agent|agent_base|controller_agent|agents|duplexagent|multi_agent|runner|a2a|remote_agent_access|global_(tool|resource)_registry|multi_agent_bridge|memory|tools|models|store|sys_operation|plugin|skills)' \
  common

echo "== 断言十 memory 不得依赖第3层及以上"
show 断言十 \
  'crate::(session|context|controller|graph|operator|workflow|react_agent|agent_base|agents|duplexagent|multi_agent|runner|a2a|remote_agent_access|global_(tool|resource)_registry|multi_agent_bridge)' \
  memory memory.rs

echo "== 断言十四 graph 不得依赖第3层及以上（2026-10-08 定层；机器门禁 tests/arch_graph_independence.rs）"
echo "   （sys_operation / plugin 属第1层，下行合法故不列入）"
show 断言十四 \
  'crate::(controller|operator|workflow|duplexagent|react_agent|agent_base|agents|multi_agent|a2a|runner|remote_agent_access|global_(tool|resource|model)_registry|multi_agent_bridge|jiuwen_)' \
  graph

echo "== 断言十五 controller 不得依赖同层(graph/operator)与第4层及以上（2026-10-08 第二轮；"
echo "   机器门禁 tests/arch_controller_layers.rs）——唯一例外同断言六-白名单"
show 断言十五 \
  'crate::(graph|operator|react_agent|controller_agent|duplexagent|multi_agent|workflow|agents|a2a|runner|remote_agent_access|global_(tool|resource|model)_registry|multi_agent_bridge|jiuwen_)' \
  controller
# 例外同断言六-白名单（2026-11-01 C04 底座搬到 agent_base；C05a 收窄为两型）
XRE='BaseAbilityManager|AgentCard' \
  show 断言十五-白名单 'crate::agent_base' controller

echo "== 断言十六 react_agent 不得命名 duplexagent（2026-10-10 E 批；"
echo "   机器门禁 tests/arch_multi_agent_layers.rs::react_agent_must_not_name_duplexagent）"
echo "   ——第4层带内【反向】边，此前无任何断言把守（断言九只守 multi_agent、"
echo "   断言三只守 duplexagent→a2a）。E 批消除 4 处生产命中（3 处彻底消除、"
echo "   1 处随 duplex feature 门控）；唯一例外为文件级除名 agent_base/rail/agent_ref.rs（C04c 拆分后收窄，原 rail/mod.rs）"
echo "   （其中的 AgentRef::as_duplex_host_agent 随 #[cfg(feature=\"duplex\")] 门控，"
echo "   本粗口径 grep 不剥 feature cfg；精确边界由配套 Rust 架构门禁检查。"
XRE='agent_base/rail/agent_ref.rs' \
  show 断言十六 'crate::duplexagent' react_agent agent_base controller_agent

echo "== 断言十七 react_agent 不得命名 remote_agent_access（2026-10-11；"
echo "   机器门禁 tests/arch_multi_agent_layers.rs::react_agent_must_not_name_remote_agent_access）"
echo "   ——架构文档“按模块允许的依赖”将该栈消费方限定为两个：duplexagent（两半都取）与"
echo "   runner/server_adapter（只取 dmq 半边）。原写的 {duplexagent, react_agent} 里"
echo "   react_agent 是把【允许方向】写成了【现存边】，runner 则被漏记，两处一并更正。"
echo "   react_agent 对 a2a 面因此零接触（断言三禁其直连、本断言断掉经旁路）；"
echo "   日后如需接入，先按架构文档“修改流程”更新规则和门禁。期望零命中（无例外文件）。"
show 断言十七 'crate::remote_agent_access' react_agent agent_base controller_agent agents.rs

echo "== 断言十八 duplexagent 不得命名 react_agent / controller_agent（2026-11-01 C07；"
echo "   机器门禁 tests/arch_agent_base_layers.rs::duplexagent_must_not_name_agent_impl_modules）"
echo "   ——本方案的核心验收线：注册表三拆后 duplex 半边只认 DuplexReActAgent，"
echo "   不再牵动另两个 agent 实现模块。期望零命中（无例外文件）。"
show 断言十八 'crate::(react_agent|controller_agent)' duplexagent

echo "完成。PROD>0 的断言即违例；TEST 命中核对架构文档“测试代码记录项”是否在案；"
echo "允许依赖边见架构文档“明确允许的例外”：session→store、session→models、store→models、"
echo "models→tools::tool_info::{ToolInfo,McpToolInfo}、controller↔agent_base（两型："
echo "AgentCard / BaseAbilityManager；controller 对其余第 4 层模块照旧禁名）、"
echo "duplexagent 三文件的 a2a client 面、workflow/components→react_agent（仅 components/）。"
echo "react_agent→duplexagent 的反向带内边已于 2026-10-10（E 批）消除，见断言十六。"
