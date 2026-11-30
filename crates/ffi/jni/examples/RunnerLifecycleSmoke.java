import com.openjiuwen.core.runner.Runner;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;
/**
 * Phase 3d-3 runtime smoke for the Rust Runner lifecycle sink.
 *
 * <p>Exercises {@link Runner#start()}, {@link Runner#release(String)} and
 * {@link Runner#stop()} — all now delegate to the Rust {@code Runner::start} /
 * {@code release} / {@code stop} via the {@code JniRunner} native bridge.
 * Asserts none throw (no {@link UnsatisfiedLinkError}, no
 * {@link UnsupportedOperationException}). {@code release} on an unknown session
 * must be a no-op (idempotent on the Rust checkpointer).
 *
 * <p>Pure-local — no network.
 *
 * <p>Run:
 * <pre>
 *   java -cp <agent-core-rust jar>:<gson>:<jackson-databind>:<jackson-core>:\
 *          <jackson-annotations>:<slf4j-api>:<reactor-core>:<reactive-streams> \
 *        -Djava.library.path=<dir of libjiuwenrust_jni.so> \
 *        RunnerLifecycleSmoke
 * </pre>
 */
public class RunnerLifecycleSmoke {
    private static final Logger LOG = LoggerFactory.getLogger(RunnerLifecycleSmoke.class);
    public static void main(String[] args) {
        boolean started = Runner.start();
        if (!started) {
            throw new IllegalStateException("Runner.start returned false");
        }

        // release on an unknown session must be a no-op (Rust checkpointer is idempotent).
        Runner.release("nonexistent_session_smoke_3d3");

        boolean stopped = Runner.stop();
        if (!stopped) {
            throw new IllegalStateException("Runner.stop returned false");
        }

        LOG.info("[smoke] Runner lifecycle OK: start() -> release(nonexistent) -> stop()");
        LOG.info("[smoke] STEP 3d-3 PASS — Rust Runner lifecycle sink live");
    }
}
