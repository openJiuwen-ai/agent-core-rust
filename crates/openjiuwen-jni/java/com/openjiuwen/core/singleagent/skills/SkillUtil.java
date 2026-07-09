/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */
package com.openjiuwen.core.singleagent.skills;

/**
 * Skill utility — holds the agent's {@link SkillManager}.
 *
 * <p>Mirrors agent-core-java's {@code SkillUtil}. jiuwen_sa_java's
 * {@code SkillRegistrar.attach} calls {@code agent.getSkillUtil().getSkillManager()}
 * to populate skills; {@code SkillTool}'s supplier reads
 * {@code getSkillManager().getAll()} live.
 *
 * <p>Slim impl: just a holder for a {@link SkillManager}. The Rust core
 * doesn't expose skill logic over JNI (skills are pure Java filesystem IO),
 * so this is entirely Java-side glue.
 */
public class SkillUtil {

    private final SkillManager skillManager;

    public SkillUtil(String sysOperationId) {
        this.skillManager = new SkillManager(sysOperationId);
    }

    public SkillManager getSkillManager() {
        return skillManager;
    }

    public void setSysOperationId(String sysOperationId) {
        skillManager.setSysOperationId(sysOperationId);
    }
}
