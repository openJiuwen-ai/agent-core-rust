/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.singleagent;

import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.core.singleagent.skills.SkillUtil;
import com.openjiuwen.core.session.stream.StreamMode;

import java.util.Iterator;
import java.util.List;
import java.util.function.Consumer;

/**
 * Single Agent Base Class.
 * <p>
 * Mirrors agent-core-java's {@code BaseAgent} — provides card, config,
 * ability_manager, skill util, invoke/stream, and registerCallback.
 * </p>
 */
public abstract class BaseAgent {

    private final AgentCard card;
    private final AbilityManager abilityManager;
    /** Skill util — lazily built during {@code configure()} via {@link #lazyInitSkill(String)}. */
    protected SkillUtil skillUtil;

    protected BaseAgent(AgentCard card) {
        this.card = card;
        this.abilityManager = new AbilityManager();
    }

    /** Set configuration. */
    public abstract BaseAgent configure(Object config);

    /** Get current configuration. */
    public abstract Object getConfig();

    public AgentCard getCard() { return card; }
    public AbilityManager getAbilityManager() { return abilityManager; }

    /**
     * Get the skill util (built during {@code configure()}).
     * Returns null if {@code configure()} hasn't been called or
     * {@code sysOperationId} wasn't set on the config.
     */
    public SkillUtil getSkillUtil() {
        return skillUtil;
    }

    /**
     * Lazily build the {@link SkillUtil} from the config's sysOperationId.
     * Called by {@code ReActAgent.configure()} so the {@link SkillManager}
     * exists before {@code SkillRegistrar.attach} scans the skills dir.
     *
     * <p>Idempotent: if a SkillUtil with the same sysOperationId already exists,
     * this is a no-op. This lets callers re-invoke {@code configure()} (e.g.
     * jiuwen_sa_java reconfigures the prompt template after skills are attached
     * to inject the "available skills" section) without wiping the skills already
     * registered into the manager.
     */
    protected void lazyInitSkill(String sysOperationId) {
        if (sysOperationId == null || sysOperationId.isBlank()) {
            this.skillUtil = null;
            return;
        }
        if (this.skillUtil != null
                && sysOperationId.equals(this.skillUtil.getSkillManager().getSysOperationId())) {
            return;
        }
        this.skillUtil = new SkillUtil(sysOperationId);
    }

    /** Non-streaming invoke. */
    public abstract Object invoke(Object inputs, Session session);

    /** Streaming execution. */
    public abstract Iterator<Object> stream(Object inputs, Session session, List<StreamMode> streamModes);

    /**
     * Register a rail/callback for a specific event.
     * <p>Mirrors agent-core-java's {@code BaseAgent.registerCallback}. The
     * default impl is a no-op; subclasses backed by Rust (the top-level
     * {@link ReActAgent}) override this to register a Java Consumer as a
     * Rust AgentRail via JNI, so the Rust react_loop_stream fires it at the
     * matching lifecycle boundary (before/after tool call, etc.).</p>
     *
     * @param event    the event to hook
     * @param callback the consumer invoked with an AgentCallbackContext
     * @param priority lower runs first (unused in the slim impl)
     * @return this agent
     */
    public BaseAgent registerCallback(AgentCallbackEvent event,
                                      Consumer<AgentCallbackContext> callback,
                                      int priority) {
        // no-op default — Rust-backed ReActAgent overrides
        return this;
    }

    /**
     * Register an {@link com.openjiuwen.core.singleagent.rail.AgentRail} on this agent.
     * <p>Mirrors agent-core-java's {@code BaseAgent.registerRail}. The slim
     * jar default is a no-op: in the rust-backed flow the rail is registered
     * on the Rust side via JNI (Phase 3d) and fired from the Rust
     * react_loop_stream at the matching lifecycle boundary. Until then this
     * satisfies compile-time symbol resolution for consumers that register
     * rails during bootstrap (e.g. {@code SystemAgentBootstrap}).
     *
     * @param rail the rail to register
     * @return this agent
     */
    public BaseAgent registerRail(com.openjiuwen.core.singleagent.rail.AgentRail rail) {
        // no-op default — Rust-backed agents register rails via JNI in Phase 3d
        return this;
    }

    /**
     * Unregister an {@link com.openjiuwen.core.singleagent.rail.AgentRail} from this agent.
     *
     * @param rail the rail to unregister
     * @return this agent
     */
    public BaseAgent unregisterRail(com.openjiuwen.core.singleagent.rail.AgentRail rail) {
        // no-op default — Rust-backed agents unregister rails via JNI in Phase 3d
        return this;
    }
}
