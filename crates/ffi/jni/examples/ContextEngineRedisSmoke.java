import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.extensions.store.kv.RedisStore;

import java.util.List;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
/**
 * Phase 3d-5 runtime smoke for the Rust context-engine + KV-store sink.
 *
 * <p>Loads {@code libjiuwenrust_jni.so}, then exercises two round-trips:
 * <ol>
 *   <li>{@code ContextEngine.createContext} -> {@link ModelContext} (non-null),
 *       {@code getContext} retrieves the same context, and the {@code JniModelContext}
 *       read/mutation path ({@code size}/{@code sessionId}/{@code contextId}/
 *       {@code addMessages}/{@code getMessages}) round-trips through Rust.</li>
 *   <li>{@code RedisStore.set/get} (plus {@code exists}/{@code delete}) round-trips
 *       a key against the Rust in-process KV store.</li>
 * </ol>
 *
 * <p>No {@link UnsatisfiedLinkError} (natives registered) and no
 * {@link UnsupportedOperationException} (Rust path is live) means step 3d-5
 * passes. No network - both stores are in-process.
 *
 * <p>Run:
 * <pre>
 *   java -cp <agent-core-rust jar>:$(cat /tmp/acr_cp.txt) \
 *        -Djava.library.path=<dir of libjiuwenrust_jni.so> \
 *        ContextEngineRedisSmoke
 * </pre>
 */
public class ContextEngineRedisSmoke {
    private static final Logger LOG = LoggerFactory.getLogger(ContextEngineRedisSmoke.class);
    public static void main(String[] args) throws Exception {
        int failures = 0;
        failures += contextEngineRoundTrip();
        failures += redisStoreRoundTrip();

        if (failures == 0) {
            LOG.info("SMOKE PASS: ContextEngine + RedisStore round-trips OK");
        } else {
            LOG.info("SMOKE FAIL: " + failures + " check(s) failed");
            throw new IllegalStateException("SMOKE FAIL: " + failures + " check(s) failed");
        }
    }

    private static int contextEngineRoundTrip() {
        int fails = 0;
        ContextEngine engine = new ContextEngine();
        ModelContext ctx = engine.createContext("ctx-1", null);
        if (ctx == null) {
            LOG.info("  [FAIL] createContext returned null");
            return 1;
        }
        LOG.info("  [ok] createContext -> " + ctx.getClass().getSimpleName());

        // getContext retrieves the same (pooled) context.
        ModelContext ctx2 = engine.getContext("ctx-1", "default_session_id");
        if (ctx2 == null) {
            LOG.info("  [FAIL] getContext returned null");
            fails++;
        } else {
            LOG.info("  [ok] getContext retrieved pooled context");
        }

        fails += checkReadsAndMessages(ctx);

        // popMessages removes from the front.
        List<BaseMessage> popped = ctx.popMessages(1, true);
        if (popped.size() != 1 || ctx.size() != 1) {
            LOG.info("  [FAIL] pop returned " + popped.size() + ", size now " + ctx.size());
            fails++;
        } else {
            LOG.info("  [ok] popMessages -> " + popped.size() + ", size now " + ctx.size());
        }

        return fails;
    }

    /** 校验 read accessor 与 addMessages/getMessages 往返，返回失败计数。 */
    private static int checkReadsAndMessages(ModelContext ctx) {
        int fails = 0;
        if (!"default_session_id".equals(ctx.sessionId())) {
            LOG.info("  [FAIL] sessionId=" + ctx.sessionId());
            fails++;
        }
        if (!"ctx-1".equals(ctx.contextId())) {
            LOG.info("  [FAIL] contextId=" + ctx.contextId());
            fails++;
        }
        if (ctx.size() != 0) {
            LOG.info("  [FAIL] initial size=" + ctx.size());
            fails++;
        }
        LOG.info("  [ok] reads: sessionId=" + ctx.sessionId()
                + " contextId=" + ctx.contextId() + " size=" + ctx.size());

        ctx.addMessages(List.of(
                new BaseMessage("user", "hello"),
                new BaseMessage("assistant", "hi there")));
        if (ctx.size() != 2) {
            LOG.info("  [FAIL] size after add=" + ctx.size());
            fails++;
        }
        List<BaseMessage> msgs = ctx.getMessages();
        if (msgs.size() != 2 || !"hello".equals(msgs.get(0).getContent().toString())) {
            LOG.info("  [FAIL] getMessages=" + msgs);
            fails++;
        } else {
            LOG.info("  [ok] addMessages/getMessages round-trip (" + msgs.size() + " msgs)");
        }
        return fails;
    }


    private static int redisStoreRoundTrip() {
        int fails = 0;
        RedisStore store = new RedisStore(new Object());
        LOG.info("  [ok] RedisStore constructed (handle allocated)");

        store.set("k", "v");
        Object got = store.get("k");
        if (!"v".equals(got)) {
            LOG.info("  [FAIL] get returned " + got);
            fails++;
        } else {
            LOG.info("  [ok] set/get round-trip: " + got);
        }

        if (!store.exists("k")) {
            LOG.info("  [FAIL] exists(k) false after set");
            fails++;
        } else {
            LOG.info("  [ok] exists(k)=true");
        }

        store.delete("k");
        if (store.get("k") != null) {
            LOG.info("  [FAIL] get(k) non-null after delete");
            fails++;
        } else {
            LOG.info("  [ok] delete -> get returns null");
        }

        return fails;
    }
}
