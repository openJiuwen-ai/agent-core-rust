/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 */

package com.openjiuwen.core.singleagent;

import com.openjiuwen.core.session.Session;
import com.openjiuwen.core.singleagent.rail.AgentCallbackContext;
import com.openjiuwen.core.singleagent.rail.AgentCallbackEvent;
import com.openjiuwen.core.singleagent.rail.AgentCallbackFirer;
import com.openjiuwen.core.singleagent.rail.AgentRail;
import com.openjiuwen.core.singleagent.schema.AgentCard;
import com.openjiuwen.core.singleagent.skills.SkillUtil;
import com.openjiuwen.core.session.stream.StreamMode;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.function.Consumer;

/**
 * Single Agent Base Class.
 * <p>
 * Mirrors agent-core-java's {@code BaseAgent} — provides card, config,
 * ability_manager, skill util, invoke/stream, and registerCallback.
 * </p>
 */
public abstract class BaseAgent implements AgentCallbackFirer {

    private final AgentCard card;
    private final AbilityManager abilityManager;
    /** Skill util — lazily built during {@code configure()} via {@link #lazyInitSkill(String)}. */
    protected SkillUtil skillUtil;

    /**
     * Registered rails, kept in registration order. Priority is honoured at fire
     * time (lower runs first, registration order breaks ties) to mirror
     * agent-core-java's {@code AgentCallbackManager}.
     */
    private final List<AgentRail> rails = new CopyOnWriteArrayList<>();
    /** Cached per-rail overridden-callback map (rebuilt on register/unregister). */
    private final Map<AgentRail, Map<AgentCallbackEvent, Consumer<AgentCallbackContext>>> railCallbacks =
            new ConcurrentHashMap<>();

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
     * Register an {@link AgentRail} on this agent.
     * <p>Mirrors agent-core-java's {@code BaseAgent.registerRail}. This base
     * implementation only stores the rail and dispatches it from
     * {@link #fireCallbackEvent} when the Java-side loop (e.g. the extension's
     * {@code ReactLoop}) fires an event through
     * {@code AgentCallbackContext#fire}.</p>
     *
     * <p>Rust-backed subclasses override this to also bridge every overridden
     * hook to the Rust agent: the single-agent {@code ReActAgent} and the duplex
     * {@code DuplexReActAgent} both forward {@code rail.getCallbacks()} entries
     * through their native {@code registerCallback}, so the Rust
     * {@code react_loop_stream} fires them. Without that override a rail is
     * stored here but never reached from the Rust loop.</p>
     *
     * @param rail the rail to register
     * @return this agent
     */
    public BaseAgent registerRail(AgentRail rail) {
        if (rail != null) {
            rails.add(rail);
            railCallbacks.put(rail, rail.getCallbacks());
            rail.init(this);
        }
        return this;
    }

    /**
     * Unregister an {@link com.openjiuwen.core.singleagent.rail.AgentRail} from this agent.
     *
     * @param rail the rail to unregister
     * @return this agent
     */
    public BaseAgent unregisterRail(AgentRail rail) {
        if (rail != null && rails.remove(rail)) {
            railCallbacks.remove(rail);
            rail.uninit(this);
        }
        return this;
    }

    /**
     * Dispatch a callback event to every registered rail whose overridden hook
     * matches the event, in priority order (lower first, registration order
     * breaks ties). Mirrors agent-core-java's
     * {@code BaseAgent.fireCallbackEvent} -> {@code AgentCallbackManager.execute}.
     *
     * <p>This is the Java-side dispatch path invoked by
     * {@code AgentCallbackContext#fire}; it is what makes force-finish / skip
     * signals from rails observable to the Java {@code ReactLoop}.
     *
     * @param event the event to fire
     * @param ctx   the callback context
     */
    @Override
    public void fireCallbackEvent(AgentCallbackEvent event, AgentCallbackContext ctx) {
        if (rails.isEmpty()) {
            return;
        }
        List<AgentRail> snapshot = new ArrayList<>(rails);
        snapshot.sort(Comparator.comparingInt(AgentRail::getPriority));
        for (AgentRail rail : snapshot) {
            Consumer<AgentCallbackContext> callback = railCallbacks.get(rail).get(event);
            if (callback != null) {
                callback.accept(ctx);
            }
        }
    }
}
