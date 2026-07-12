import com.openjiuwen.core.context.ContextEngine;
import com.openjiuwen.core.context.ModelContext;
import com.openjiuwen.core.foundation.llm.schema.BaseMessage;
import com.openjiuwen.extensions.store.kv.RedisStore;

import java.util.List;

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

    public static void main(String[] args) throws Exception {
        int failures = 0;
        failures += contextEngineRoundTrip();
        failures += redisStoreRoundTrip();

        if (failures == 0) {
            System.out.println("SMOKE PASS: ContextEngine + RedisStore round-trips OK");
        } else {
            System.out.println("SMOKE FAIL: " + failures + " check(s) failed");
            System.exit(1);
        }
    }

    private static int contextEngineRoundTrip() {
        int fails = 0;
        ContextEngine engine = new ContextEngine();
        ModelContext ctx = engine.createContext("ctx-1", null);
        if (ctx == null) {
            System.out.println("  [FAIL] createContext returned null");
            return 1;
        }
        System.out.println("  [ok] createContext -> " + ctx.getClass().getSimpleName());

        // getContext retrieves the same (pooled) context.
        ModelContext ctx2 = engine.getContext("ctx-1", "default_session_id");
        if (ctx2 == null) {
            System.out.println("  [FAIL] getContext returned null");
            fails++;
        } else {
            System.out.println("  [ok] getContext retrieved pooled context");
        }

        // JniModelContext read accessors -> Rust.
        if (!"default_session_id".equals(ctx.sessionId())) {
            System.out.println("  [FAIL] sessionId=" + ctx.sessionId());
            fails++;
        }
        if (!"ctx-1".equals(ctx.contextId())) {
            System.out.println("  [FAIL] contextId=" + ctx.contextId());
            fails++;
        }
        if (ctx.size() != 0) {
            System.out.println("  [FAIL] initial size=" + ctx.size());
            fails++;
        }
        System.out.println("  [ok] reads: sessionId=" + ctx.sessionId()
                + " contextId=" + ctx.contextId() + " size=" + ctx.size());

        // addMessages + getMessages round-trip through Rust.
        List<BaseMessage> added = ctx.addMessages(List.of(
                new BaseMessage("user", "hello"),
                new BaseMessage("assistant", "hi there")));
        if (ctx.size() != 2) {
            System.out.println("  [FAIL] size after add=" + ctx.size());
            fails++;
        }
        List<BaseMessage> msgs = ctx.getMessages();
        if (msgs.size() != 2 || !"hello".equals(msgs.get(0).getContent().toString())) {
            System.out.println("  [FAIL] getMessages=" + msgs);
            fails++;
        } else {
            System.out.println("  [ok] addMessages/getMessages round-trip (" + msgs.size() + " msgs)");
        }

        // popMessages removes from the front.
        List<BaseMessage> popped = ctx.popMessages(1, true);
        if (popped.size() != 1 || ctx.size() != 1) {
            System.out.println("  [FAIL] pop returned " + popped.size() + ", size now " + ctx.size());
            fails++;
        } else {
            System.out.println("  [ok] popMessages -> " + popped.size() + ", size now " + ctx.size());
        }

        return fails;
    }

    private static int redisStoreRoundTrip() {
        int fails = 0;
        RedisStore store = new RedisStore(new Object());
        System.out.println("  [ok] RedisStore constructed (handle allocated)");

        store.set("k", "v");
        Object got = store.get("k");
        if (!"v".equals(got)) {
            System.out.println("  [FAIL] get returned " + got);
            fails++;
        } else {
            System.out.println("  [ok] set/get round-trip: " + got);
        }

        if (!store.exists("k")) {
            System.out.println("  [FAIL] exists(k) false after set");
            fails++;
        } else {
            System.out.println("  [ok] exists(k)=true");
        }

        store.delete("k");
        if (store.get("k") != null) {
            System.out.println("  [FAIL] get(k) non-null after delete");
            fails++;
        } else {
            System.out.println("  [ok] delete -> get returns null");
        }

        return fails;
    }
}
