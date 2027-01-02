package com.openjiuwen.jni;

import com.openjiuwen.core.duplexagent.DuplexReActAgent;
import com.openjiuwen.core.duplexagent.SessionOutput;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;
import com.openjiuwen.core.duplexagent.sessionloop.SessionEngine;
import com.openjiuwen.core.duplexagent.sessionadapter.A2aIngressAdapter;
import com.openjiuwen.core.duplexagent.sessionadapter.A2aRpcHandler;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

import java.time.Duration;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;
import java.util.stream.Stream;

import static java.util.concurrent.CompletableFuture.completedStage;
import static org.junit.jupiter.api.Assertions.*;

@Timeout(15)
class SessionEngineTest {
    private static final Scope SCOPE = new Scope("tenant", "host", "device", "session");
    private static final Definition DEFINITION = new Definition("host", "SA", "{}", List.of(), List.of());

    private static Receipt applied(String id, long version) {
        return new Receipt(id, "APPLIED", "", version, Optional.empty());
    }

    private static Input input(String id) {
        return new Input(id, "问候 👋", Optional.empty(), Duration.ofSeconds(6), Map.of("trace", "jvm"));
    }

    private static Handle handle(Consumer<String> cancel, CompletionStage<Receipt> stopped) {
        return new Handle() {
            @Override public void cancel(String reason) { cancel.accept(reason); }
            @Override public CompletionStage<Receipt> stopped() { return stopped; }
        };
    }

    private static <T> T await(CompletionStage<T> stage) throws Exception {
        return stage.toCompletableFuture().get(5, TimeUnit.SECONDS);
    }

    private static class Harness implements Hooks, Output {
        final BlockingQueue<Write> writes = new LinkedBlockingQueue<>();
        final BlockingQueue<String> sent = new LinkedBlockingQueue<>();
        final CompletableFuture<String> outputSealed = new CompletableFuture<>();
        final BlockingQueue<Answer> answers = new LinkedBlockingQueue<>();
        final AtomicInteger opened = new AtomicInteger();

        Agent start(Model model) {
            return start(model, Map.of(), Optional.empty());
        }

        Bindings bindings(Model model, Map<String, Tools> tools, Optional<Replies> replies) {
            return new Bindings(this, (scope, generation) -> {
                opened.incrementAndGet();
                return SessionEngine.context(minimum -> completedStage(
                                new Snapshot(minimum, List.of(), Map.of(), Map.of(), false)),
                        (round, use) -> completedStage(Stream.concat(round.view().history().stream(), round.input().stream()).toList()),
                        (write, view) -> write, write -> {
                            writes.add(write);
                            var receipts = new HashMap<String,Receipt>();
                            write.parts().keySet().forEach(k -> receipts.put(k, applied(k, write.revision())));
                            return completedStage(receipts);
                        }, commit -> completedStage(Map.of()));
            }, this, model, Map.of(), tools, replies);
        }

        Agent start(Model model, Map<String, Tools> tools, Optional<Replies> replies) {
            var ports = bindings(model, tools, replies);
            var definition = replies.isPresent()
                    ? new Definition("host", "DA", "{}", List.of(), List.of()) : DEFINITION;
            return SessionEngine.start(definition, ports);
        }

        @Override public CompletionStage<View> beforeRound(View view) { return completedStage(view); }
        @Override public CompletionStage<RoundInput> beforeModelCall(RoundInput input) { return completedStage(input); }
        @Override public CompletionStage<Answer> afterModelCall(RoundInput input, Answer answer) { return completedStage(answer); }
        @Override public CompletionStage<Answer> afterRound(RoundInput input, Answer answer, String completion) {
            answers.add(answer);
            return completedStage(answer);
        }
        @Override public CompletionStage<Answer> failure(View view, List<Message> input, String reason) {
            return CompletableFuture.failedStage(new IllegalStateException(reason));
        }
        @Override public CompletionStage<Receipt> send(View view, long seq, String text) {
            sent.add(text);
            return completedStage(applied(view.originId(), view.revision()));
        }
        @Override public CompletionStage<Receipt> seal(View view, long cursor, String completion) {
            outputSealed.complete(completion);
            return Output.super.seal(view, cursor, completion);
        }
        @Override public CompletionStage<Receipt> end(View view, String reason) {
            return completedStage(applied(view.originId(), view.revision()));
        }
    }

    @Test void requestAttributesKeepRoutingAndInternalStateReadOnly() {
        assertFalse(Input.editableAttribute(null));
        for (var key : List.of("", " ", "query", "source", "remaining", "rail.internal", "sdkEndpoint",
                "requestWire", "turnIdentity", "persist.writer", "env.state", "sdk.private", "reference.id")) {
            assertFalse(Input.editableAttribute(key), key);
        }
        assertTrue(Input.editableAttribute("rail.request.name"));
        assertTrue(Input.editableAttribute("locale"));
    }

    private static final class EditHarness extends Harness {
        final LinkedBlockingQueue<View> prepared = new LinkedBlockingQueue<>();
        final LinkedBlockingQueue<RoundInput> matched = new LinkedBlockingQueue<>();
        final LinkedBlockingQueue<RoundInput> modeled = new LinkedBlockingQueue<>();
        final LinkedBlockingQueue<Input> finished = new LinkedBlockingQueue<>();

        @Override public CompletionStage<Input> beforeInvoke(Scope scope, long generation, Input input) {
            var attributes = new HashMap<>(input.attributes());
            attributes.put("query", "stale");
            attributes.put("locale", "zh");
            attributes.remove("old");
            var id = input.inputId();
            var budget = input.remaining();
            var target = input.replyTo();
            switch (id) {
                case "identity" -> id = "forged";
                case "route" -> attributes.put("sdkEndpoint", "forged");
                case "budget" -> budget = budget.plusSeconds(1);
                case "target" -> target = Optional.of("forged");
                case "reserved" -> attributes.put("env.role", "forged");
                case "error" -> throw new IllegalStateException("ignored");
                default -> { }
            }
            return completedStage(new Input(id, "edited", target, budget, attributes));
        }
        @Override public CompletionStage<View> beforeRound(View view) {
            prepared.add(view);
            return completedStage(view);
        }
        @Override public CompletionStage<Void> afterInvoke(Scope scope, long generation, Input input, Receipt receipt) {
            finished.add(input);
            return CompletableFuture.failedStage(new IllegalStateException("observer failure"));
        }
    }

    @Test void onlyValidEditsReachMatcherModelHistoryAndAfterInvoke() throws Exception {
        var test = new EditHarness();
        var base = test.bindings((round, sink) -> {
            test.modeled.add(round);
            sink.accept(new Frame(1, "", false, Optional.of(new Answer("done", List.of(), false))));
            return handle(reason -> {}, completedStage(applied("stopped", 0)));
        }, Map.of(), Optional.empty());
        Matcher guard = round -> {
            test.matched.add(round);
            return completedStage(new Match("MISS", Optional.empty(), Set.of()));
        };
        var ports = new Bindings(test, base.contextFactory(), test, base.model(),
                Map.of("guard", guard), Map.of(), Optional.empty(), ReceiptBoundary.AFTER_FOLLOW_UPS);
        var def = new Definition("host", "SA", "{}", List.of("guard"), List.of());
        try (var agent = DuplexReActAgent.forSessions(def, ports)) {
            var session = await(agent.openSession(SCOPE, Map.of("old", "snapshot")));
            for (var id : List.of("valid", "identity", "route", "budget", "target", "reserved", "error")) {
                var original = new Input(id, "original", Optional.empty(), Duration.ofSeconds(5),
                        Map.of("sdkEndpoint", "fixed", "old", "input"));
                assertEquals("COMMITTED", await(session.submit(original).completed()).status(), id);
                var expected = id.equals("valid") ? "edited" : "original";
                var view = test.prepared.remove();
                assertEquals(id, view.originId());
                assertEquals("fixed", view.environment().get("sdkEndpoint"));
                assertEquals(expected, view.environment().get("query"));
                assertEquals(id.equals("valid") ? "snapshot" : "input", view.environment().get("old"));
                assertEquals(id.equals("valid"), view.environment().containsKey("locale"));
                assertEquals(expected, test.matched.remove().input().getLast().content());
                assertEquals(expected, test.modeled.remove().input().getLast().content());
                assertEquals(expected, test.writes.remove().segment().getFirst().content());
                var observed = test.finished.poll(2, TimeUnit.SECONDS);
                assertNotNull(observed);
                assertEquals(expected, observed.text());
                assertEquals(original.remaining(), observed.remaining());
                assertEquals(original.replyTo(), observed.replyTo());
                assertEquals(id, observed.inputId());
            }
        }
    }

    @Test void evaluationUsesModelHooksWithoutPublishingFramesOrWritingHistory() throws Exception {
        var observed = new CopyOnWriteArrayList<String>();
        var test = new Harness() {
            @Override public CompletionStage<RoundInput> beforeModelCall(RoundInput input) {
                observed.add("before:" + input.view().originId());
                return completedStage(input);
            }
            @Override public CompletionStage<Answer> afterModelCall(RoundInput input, Answer answer) {
                observed.add("after:" + input.view().originId());
                return completedStage(new Answer("checked", answer.calls(), false));
            }
        };
        var requests = new LinkedBlockingQueue<RoundInput>();
        var agent = test.start((round, sink) -> {
            requests.add(round);
            sink.accept(new Frame(1, "preview", false, Optional.empty()));
            var plan = new Answer("", List.of(new Call("one", "window", "{}")), false);
            sink.accept(new Frame(2, "", false, Optional.of(plan)));
            return handle(reason -> {}, completedStage(applied("stopped", 0)));
        });
        try {
            var session = (ObservedSession) await(agent.openSession(SCOPE, Map.of()));
            for (String id : List.of("first", "second")) {
                var answer = await(session.evaluate(input(id)));
                assertEquals("checked", answer.text());
                assertEquals("window", answer.calls().get(0).name());
                var round = requests.remove();
                assertTrue(round.view().epoch() < 0);
                assertEquals(id, round.view().environment().get("inputId"));
                assertEquals(id, round.input().get(0).id());
                assertTrue(round.view().history().isEmpty());
                assertTrue(round.toolsAllowed());
            }
            assertEquals(List.of("before:first", "after:first", "before:second", "after:second"), observed);
            assertTrue(test.sent.isEmpty());
            assertTrue(test.answers.isEmpty());
            assertTrue(test.writes.isEmpty());
        } finally {
            await(agent.stop("CANCEL"));
        }
    }

    @Test void formalRaceUsesTheModelEpochAndCommitsOnlyTheSilentWinner() throws Exception {
        var test = new Harness();
        var definition = new Definition("host", "SA", "{}", List.of(), List.of("rejector_llm"));
        var pending = new CompletableFuture<Match>();
        var started = new CompletableFuture<RoundInput>();
        var model = new CompletableFuture<RoundInput>();
        var base = test.bindings((round, sink) -> {
            model.complete(round);
            var plan = new Answer("", List.of(new Call("window", "must_not_run", "{}")), false);
            sink.accept(new Frame(1, "", false, Optional.of(plan)));
            return handle(reason -> {}, completedStage(applied("stopped", 0)));
        }, Map.of(), Optional.empty());
        var ports = new Bindings(base.hooks(), base.contextFactory(), base.output(), base.model(),
                Map.of("rejector_llm", round -> { started.complete(round); return pending; }),
                base.executors(), base.replies());
        try (var agent = DuplexReActAgent.forSessions(definition, ports)) {
            var session = await(agent.openSession(SCOPE, Map.of()));
            assertFalse(started.isDone());
            assertFalse(model.isDone());
            var submitted = session.submit(input("noise"));
            var round = await(started);
            assertTrue(round.view().epoch() > 0);
            assertEquals(await(model).view().epoch(), round.view().epoch());
            assertEquals(await(model).input(), round.input());
            assertTrue(test.writes.isEmpty());
            pending.complete(new Match("HIT", Optional.of(DuplexReActAgent.rejectVoice()), Set.of("noise")));
            assertEquals("COMMITTED", await(submitted.completed()).status());
            assertEquals("COMPLETE", await(test.outputSealed));
            var write = test.writes.poll(2, TimeUnit.SECONDS);
            assertNotNull(write);
            assertEquals(List.of("问候 👋", "<silent/>"), write.segment().stream().map(Message::content).toList());
            assertTrue(write.segment().getLast().calls().isEmpty());
            assertTrue(test.sent.isEmpty());
        }
    }

    @Test void cancellingEvaluationStopsOnlyItsModelAndDiscardsLateFrames() throws Exception {
        var test = new Harness();
        var started = new CompletableFuture<FrameSink>();
        var stopped = new CompletableFuture<Receipt>();
        var agent = test.start((round, sink) -> {
            if ("pending".equals(round.view().originId())) {
                started.complete(sink);
                return handle(reason -> stopped.complete(applied("stopped", 1)), stopped);
            }
            sink.accept(new Frame(1, "", false, Optional.of(new Answer("next", List.of(), false))));
            return handle(reason -> {}, completedStage(applied("stopped", 0)));
        });
        try {
            var session = (ObservedSession) await(agent.openSession(SCOPE, Map.of()));
            var candidate = session.evaluate(input("pending")).toCompletableFuture();
            var sink = await(started);
            assertTrue(candidate.cancel(false));
            await(stopped);
            assertEquals("CLOSED", sink.fail("late", false).status());
            assertEquals("COMMITTED", await(session.submit(input("new")).completed()).status());
            assertEquals("next", test.answers.remove().text());
        } finally {
            await(agent.stop("CANCEL"));
        }
    }

    @Test void evaluationDeadlineRevokesOnlyTheCandidateAndLeavesTheSessionUsable() throws Exception {
        var test = new Harness();
        var stopped = new CompletableFuture<Receipt>();
        var agent = test.start((round, sink) -> {
            if ("expiring".equals(round.view().originId())) {
                return handle(reason -> stopped.complete(applied("expired", 1)), stopped);
            }
            sink.accept(new Frame(1, "", false, Optional.of(new Answer("ok", List.of(), false))));
            return handle(reason -> {}, completedStage(applied("stopped", 0)));
        });
        try {
            var session = (ObservedSession) await(agent.openSession(SCOPE, Map.of()));
            var voice = new Input("expiring", "candidate", Optional.empty(), Duration.ofSeconds(1), Map.of());
            var error = assertThrows(ExecutionException.class, () -> await(session.evaluate(voice)));
            assertTrue(error.getCause().getMessage().contains("timeout"));
            await(stopped);
            assertTrue(test.writes.isEmpty());
            assertTrue(test.sent.isEmpty());
            assertEquals("COMMITTED", await(session.submit(input("next")).completed()).status());
            assertEquals("ok", test.answers.remove().text());
        } finally {
            await(agent.stop("CANCEL"));
        }
    }

    @Test void publicSessionFacadeKeepsOneGenerationAndSealsEachInputOnce() throws Exception {
        var test = new Harness();
        var ports = test.bindings((round, sink) -> {
            var text = round.view().originId();
            var answer = new Answer(text, List.of(), false, Map.of());
            sink.accept(new Frame(1, "", false, Optional.of(answer)));
            return handle(reason -> {}, completedStage(applied("stopped", 0)));
        }, Map.of(), Optional.empty());
        assertEquals(ReceiptBoundary.COMMIT, ports.receiptBoundary());
        var answers = new LinkedBlockingQueue<String>();
        var endpoints = new ConcurrentHashMap<String, SessionOutput.Endpoint>();
        var output = new SessionOutput(view -> endpoints.get(view.environment().get("inputId")), item -> item);
        var bound = new Bindings(test, ports.contextFactory(), output, ports.model(), Map.of(),
                Map.of(), Optional.empty(), ReceiptBoundary.AFTER_FOLLOW_UPS);
        try (var agent = DuplexReActAgent.forSessions(DEFINITION, bound)) {
            var session = await(agent.openSession(SCOPE, Map.of()));
            assertSame(session, await(agent.openSession(SCOPE, Map.of())));
            for (String id : List.of("u1", "u2")) {
                endpoints.put(id, new SessionOutput.Endpoint((v, n, chunk) -> completedStage(null),
                        (v, cursor, reason, text) -> answers.add(text)));
                var request = session.submit(input(id));
                assertEquals("ADMITTED", await(request.admitted()).status());
                assertEquals("COMMITTED", await(request.completed()).status());
                assertEquals(id, answers.remove());
                endpoints.remove(id);
            }
            assertTrue(answers.isEmpty());
            assertEquals(1, test.opened.get());
            assertEquals("APPLIED", await(session.release("done")).status());
        }
    }

    @Test void reconnectAndCommitThroughNativeLoop() throws Exception {
        var test = new Harness();
        var observed = new CompletableFuture<RoundInput>();
        var agent = test.start((round, sink) -> {
            observed.complete(round);
            sink.accept(new Frame(1, "你好", false, Optional.empty()));
            var answer = new Answer("你好🌍", List.of(), false, Map.of("finishReason", "stop"));
            sink.accept(new Frame(2, "", false, Optional.of(answer)));
            return handle(reason -> {}, completedStage(applied("stopped", 0)));
        });
        try {
            var first = agent.openSession(SCOPE, Map.of());
            var second = agent.openSession(SCOPE, Map.of());
            var session = await(first);
            assertSame(session, await(second));
            assertEquals(1, test.opened.get());
            var turn = session.submit(input("first"));
            var terminal = await(turn.completed());
            assertEquals("COMMITTED", terminal.status(), terminal::toString);
            assertEquals("问候 👋", await(observed).input().getFirst().content());
            assertEquals("stop", test.answers.element().completionMetadata().get("finishReason"));
            var write = test.writes.poll(2, TimeUnit.SECONDS);
            assertNotNull(write);
            assertEquals("你好🌍", write.segment().getLast().content());
            // COMMITTED 表示回合已提交，输出队列仍可能在异步发送最后一帧。
            assertEquals("COMPLETE", await(test.outputSealed));
            assertEquals("你好🌍", String.join("", test.sent));
            assertEquals(await(session.release("done")), await(session.released()));
            assertNotSame(session, await(agent.openSession(SCOPE, Map.of())));
            assertEquals(2, test.opened.get());
        } finally {
            await(agent.stop("CANCEL"));
        }
    }

    @Test void invalidStopDoesNotShutDownTheAgentAndObserversAreIndependent() throws Exception {
        var test = new Harness();
        var agent = test.start((round, sink) -> { throw new AssertionError("unexpected model invocation"); });
        try {
            var rejected = await(agent.stop("invalid"));
            assertEquals("REJECTED", rejected.status());
            assertEquals("mode", rejected.reason());
            var published = await(agent.reloadDefinition(DEFINITION));
            assertEquals("APPLIED", published.status());

            var session = await(agent.openSession(SCOPE, Map.of()));
            var first = session.released().toCompletableFuture();
            var second = session.released();
            assertTrue(first.cancel(false));
            assertFalse(second.toCompletableFuture().isDone());

            var releases = new ArrayList<CompletionStage<Receipt>>();
            for (int i = 0; i < 24; i++) {
                releases.add(CompletableFuture.supplyAsync(() -> session.release("done")).thenCompose(stage -> stage));
            }
            var result = await(second);
            for (var stage : releases) assertEquals(result, await(stage));
            assertEquals(result, await(session.released()));
            assertEquals("REJECTED", await(session.submit(input("late")).admitted()).status());

            var stopped = await(agent.stop("CANCEL"));
            assertEquals("APPLIED", stopped.status());
            assertEquals(stopped, await(agent.stop("DRAIN")));
            var late = await(agent.reloadDefinition(DEFINITION));
            assertEquals("REJECTED", late.status());
            assertEquals(published.version(), late.version());
            assertThrows(ExecutionException.class, () -> await(agent.openSession(SCOPE, Map.of())));
        } finally {
            await(agent.stop("CANCEL"));
        }
    }

    @Test void cancellationBeforeHandleIsInstalledAndLateFrames() throws Exception {
        var test = new Harness();
        var started = new CompletableFuture<FrameSink>();
        var gate = new CompletableFuture<Void>();
        var cancelled = new CompletableFuture<String>();
        var stopped = new CompletableFuture<Receipt>();
        var agent = test.start((round, sink) -> {
            started.complete(sink);
            gate.join();
            return handle(reason -> {
                cancelled.complete(reason);
                stopped.complete(applied("stopped", 0));
            }, stopped);
        });
        try {
            var session = await(agent.openSession(SCOPE, Map.of()));
            var turn = session.submit(input("cancel"));
            var sink = await(started);
            var cancel = session.cancel(new Target("INPUT", "cancel"), "abort");
            await(cancel);
            gate.complete(null);
            assertNotNull(await(cancelled));
            assertNotEquals("COMMITTED", await(turn.completed()).status());
            assertNotEquals("APPLIED", sink.accept(new Frame(1, "late", false, Optional.empty())).status());
            assertTrue(test.writes.isEmpty());
        } finally {
            gate.complete(null);
            stopped.complete(applied("stopped", 0));
            await(agent.stop("CANCEL"));
        }
    }

    @Test void failedReceiverDoesNotAcknowledgeTheReplyOrChangeItsIdentity() throws Exception {
        var test = new Harness();
        var ingress = new A2aIngressAdapter();
        var seen = new CopyOnWriteArrayList<String>();
        var agent = test.start((round, sink) -> {
            sink.accept(new Frame(1, "", false, Optional.of(new Answer("ok", List.of(), false))));
            return handle(reason -> {}, completedStage(applied("model", 0)));
        }, Map.of(), Optional.of(ingress));
        try {
            var session = await(agent.openSession(SCOPE, Map.of()));
            var message = new Input("delegated", "go", Optional.of("task"), Duration.ofSeconds(6), Map.of());
            var submission = ingress.submit(session, message, "link", reply -> {
                seen.add(reply.receiptId());
                if (seen.size() == 1) throw new IllegalStateException("host delivery failed");
            });
            assertEquals("REPLIED", await(submission.completed()).status());
            assertEquals(2, seen.size());
            assertEquals(seen.getFirst(), seen.getLast());
        } finally {
            await(agent.stop("CANCEL"));
        }
    }

    @Test void cancellationReturnsAControlStageWhileTerminalDeliveryIsInProgress() throws Exception {
        var ingress = new A2aIngressAdapter();
        var rpc = new A2aRpcHandler(ingress);
        var delivering = new CompletableFuture<Void>();
        var allowDelivery = new CompletableFuture<Void>();
        var agent = new Harness().start((round, sink) -> {
            sink.accept(new Frame(1, "", false, Optional.of(new Answer("ok", List.of(), false))));
            return handle(reason -> {}, completedStage(applied("model", 0)));
        }, Map.of(), Optional.of(ingress));
        try {
            var session = await(agent.openSession(SCOPE, Map.of()));
            var message = new Input("delegated", "go", Optional.of("task"), Duration.ofSeconds(8), Map.of());
            var submission = ingress.submit(session, message, reply -> {
                delivering.complete(null);
                allowDelivery.join();
            });
            await(delivering);
            var body = """
                    {"jsonrpc":"2.0","id":"cancel","method":"tasks/cancel","params":{"id":"task"}}
                    """;
            var request = await(CompletableFuture.supplyAsync(() -> rpc.parse(body, Map.of())));
            assertNull(request.send());
            assertNotNull(request.control());
            assertFalse(request.control().toCompletableFuture().isDone());
            allowDelivery.complete(null);
            assertTrue(await(request.control()).contains("TASK_STATE_REJECTED"));
            assertEquals("REPLIED", await(submission.completed()).status());
        } finally {
            allowDelivery.complete(null);
            await(agent.stop("CANCEL"));
        }
    }

    @Test void retainedToolChannelOutlivesThePhysicalHandleButCannotCrossGenerations() throws Exception {
        var test = new Harness();
        var channel = new CompletableFuture<BoundCall>();
        var projected = new CompletableFuture<Boolean>();
        var tool = new Tools() {
            @Override public CompletionStage<Map<String, Policy>> refresh(String tenant, String source) {
                return completedStage(Map.of("lookup", new Policy("SHORT", false, false, false, true, 0)));
            }
            @Override public CompletionStage<Call> beforeToolCall(Execution execution) {
                return completedStage(execution.call());
            }
            @Override public Handle execute(Execution execution, BoundCall bound) {
                channel.complete(bound);
                bound.report(report(ReportKind.COMPLETED, "answer", true));
                return handle(reason -> {}, completedStage(applied("tool", 0)));
            }
            private java.util.function.BooleanSupplier grant;
            @Override public CompletionStage<Report> afterToolCall(Execution request, Report report,
                    java.util.function.BooleanSupplier live, Consumer<Map<String, String>> effects) {
                grant = live;
                effects.accept(Map.of("accepted", "ok"));
                return completedStage(report);
            }
            @Override public void confirm(Execution execution, String delivery, long version, Map<String, String> effects) {
                projected.complete(grant.getAsBoolean() && "answer".equals(delivery) && "ok".equals(effects.get("accepted")));
            }
        };
        var completed = new CompletableFuture<Void>();
        var agent = test.start((round, sink) -> {
            boolean user = round.view().source().equals("U");
            var calls = user ? List.of(new Call("call", "lookup", "{}")) : List.<Call>of();
            sink.accept(new Frame(1, "", user, Optional.of(new Answer(user ? "" : "done", calls, user))));
            if (!user) completed.complete(null);
            return handle(reason -> {}, completedStage(applied("model", 0)));
        }, Map.of("tools", tool), Optional.empty());
        try {
            assertEquals("APPLIED", await(agent.refreshCapabilities("tenant", "tools")).status());
            var session = await(agent.openSession(SCOPE, Map.of()));
            await(session.submit(input("first")).completed());
            assertTrue(await(projected));
            await(completed);
            var retained = await(channel);
            var late = report(ReportKind.WORKING, "late", false);
            assertEquals("ACCEPTED", retained.report(late).status());
            await(session.release("done"));
            assertNotSame(session, await(agent.openSession(SCOPE, Map.of())));
            assertEquals("CLOSED", retained.report(late).status());
        } finally {
            await(agent.stop("CANCEL"));
        }
    }

    private static final class Staged extends Harness
            implements StageHookProvider, StageHooks, Tools, StageToolProvider, StageTools {
        final AtomicInteger binds = new AtomicInteger();
        final AtomicInteger hooks = new AtomicInteger();
        final AtomicInteger tools = new AtomicInteger();
        final BlockingQueue<HookContext<?>> calls = new LinkedBlockingQueue<>();
        final CompletableFuture<HookContext<ToolEnd>> projected = new CompletableFuture<>();
        final CompletableFuture<HookContext<ToolConfirm>> confirmed = new CompletableFuture<>();
        final CompletableFuture<ToolRevocation> revoked = new CompletableFuture<>();
        final BlockingQueue<String> retired = new LinkedBlockingQueue<>();
        final CompletableFuture<Report> delayed = new CompletableFuture<>();
        final boolean hold;
        Staged(boolean hold) { this.hold = hold; }

        @Override public void bind(Chains chains) { binds.incrementAndGet(); }
        @Override public Set<String> metadataKeys() { return Set.of("business"); }
        @Override public StageHooks stageHooks() {
            assertEquals(1, binds.get());
            hooks.incrementAndGet();
            return this;
        }
        @Override public StageTools stageTools() {
            assertEquals(1, binds.get());
            tools.incrementAndGet();
            return this;
        }

        private <P> P record(HookContext<P> context) {
            calls.add(context);
            return context.payload();
        }

        @Override public CompletionStage<Input> beforeInvoke(HookContext<Input> context) {
            var original = record(context);
            var attributes = new LinkedHashMap<>(original.attributes());
            attributes.put("rail.request.updated", "true");
            return completedStage(new Input(original.inputId(), original.text(), original.replyTo(),
                    original.remaining(), attributes));
        }
        @Override public CompletionStage<Void> afterInvoke(HookContext<InvokeEnd> context) {
            record(context);
            return completedStage(null);
        }
        @Override public CompletionStage<View> beforeRound(HookContext<RoundStart> context) {
            return completedStage(record(context).view());
        }
        @Override public CompletionStage<RoundInput> beforeModelCall(HookContext<RoundInput> context) {
            return completedStage(record(context));
        }
        @Override public CompletionStage<Answer> afterModelCall(HookContext<ModelEnd> context) {
            return completedStage(record(context).answer());
        }
        @Override public CompletionStage<Answer> afterRound(HookContext<RoundEnd> context) {
            return completedStage(record(context).answer());
        }
        @Override public CompletionStage<Void> onModelException(HookContext<ModelFaultInfo> context) {
            record(context);
            return completedStage(null);
        }
        @Override public CompletionStage<Answer> failure(HookContext<FallbackInfo> context) {
            return CompletableFuture.failedStage(new IllegalStateException(record(context).reason()));
        }
        @Override public CompletionStage<Map<String, Policy>> refresh(String tenant, String source) {
            return completedStage(Map.of("lookup", new Policy("SHORT", false, false, false, true, 0)));
        }
        @Override public CompletionStage<Call> beforeToolCall(Execution execution) {
            throw new AssertionError("legacy hook");
        }
        @Override public CompletionStage<Call> beforeToolCall(HookContext<ToolStart> ctx) {
            return completedStage(record(ctx).execution().call());
        }
        @Override public Handle execute(Execution execution, BoundCall bound) {
            bound.report(report(ReportKind.COMPLETED, "delivery", true));
            return handle(reason -> {}, completedStage(applied("tool", 0)));
        }
        @Override public CompletionStage<Report> afterToolCall(HookContext<ToolEnd> ctx) {
            var end = record(ctx);
            end.effects().accept(Map.of("z", "first"));
            end.effects().accept(Map.of("a", "second"));
            projected.complete(ctx);
            return hold ? delayed : completedStage(end.fact());
        }
        @Override public CompletionStage<Void> onToolException(HookContext<ToolFaultInfo> context) {
            record(context);
            return completedStage(null);
        }
        @Override public void confirm(HookContext<ToolConfirm> ctx) {
            record(ctx);
            if (ctx.live().getAsBoolean() && projected.join().live().getAsBoolean()) confirmed.complete(ctx);
        }
        @Override public void releaseGroup(String groupId) { retired.add(groupId); }
        @Override public void revoke(ToolRevocation value) { revoked.complete(value); }

        Agent startStaged() {
            return start((round, sink) -> {
                boolean user = "U".equals(round.view().source());
                var plan = user ? List.of(new Call("c", "lookup", "{}")) : List.<Call>of();
                sink.accept(new Frame(1, "", user, Optional.of(new Answer(user ? "" : "done", plan, user))));
                return handle(reason -> {}, completedStage(applied("model", 0)));
            }, Map.of("tools", this, "alias", this), Optional.empty());
        }
    }

    @Test void stagedCallbacksUseOnlyFrozenMetadataAndConfirmInRegistrationOrder() throws Exception {
        var test = new Staged(false);
        var agent = test.startStaged();
        try {
            assertEquals("APPLIED", await(agent.refreshCapabilities("tenant", "tools")).status());
            var session = await(agent.openSession(SCOPE, Map.of()));
            var input = new Input("first", "query", Optional.empty(), Duration.ofSeconds(5),
                    Map.of("business", "yes", "rail.request.tag", "one", "sdk.secret", "hidden", "other", "hidden"));
            assertEquals("COMMITTED", await(session.submit(input).completed()).status());
            var end = await(test.projected);
            var confirmation = await(test.confirmed);
            assertEquals(end.payload().projectionId(), confirmation.payload().projectionId());
            assertEquals(List.of("z", "a"), List.copyOf(confirmation.payload().effects().keySet()));
            assertEquals(end.payload().execution().groupId(), test.retired.poll(4, TimeUnit.SECONDS));
            assertTrue(test.retired.isEmpty());
            assertFalse(test.revoked.isDone());
            assertEquals(1, test.hooks.get());
            assertEquals(1, test.tools.get());
            assertTrue(test.answers.isEmpty());
            var first = test.calls.remove();
            assertInstanceOf(Input.class, first.payload());
            assertFalse(first.live().getAsBoolean());
            assertEquals(Map.of("business", "yes", "rail.request.tag", "one"), first.metadata());
            var expected = Map.of("business", "yes", "rail.request.tag", "one", "rail.request.updated", "true");
            for (var ctx : test.calls) {
                assertEquals(expected, ctx.metadata(), ctx.payload().getClass().getSimpleName());
                assertEquals(SCOPE, ctx.scope());
                assertEquals(first.generation(), ctx.generation());
            }
            assertThrows(UnsupportedOperationException.class, () -> confirmation.metadata().clear());
        } finally {
            await(agent.stop("CANCEL"));
        }
    }

    @Test void cancellationRevokesOnlyThePendingJavaProjection() throws Exception {
        var test = new Staged(true);
        var agent = test.startStaged();
        try {
            await(agent.refreshCapabilities("tenant", "tools"));
            var session = await(agent.openSession(SCOPE, Map.of()));
            await(session.submit(input("first")).completed());
            var projection = await(test.projected);
            assertTrue(projection.live().getAsBoolean());
            await(session.cancel(new Target("CALL", "c"), "cancel"));
            var revocation = await(test.revoked);
            assertEquals(projection.payload().projectionId(), revocation.projectionId());
            assertFalse(projection.live().getAsBoolean());
            test.delayed.complete(projection.payload().fact());
            await(session.release("done"));
            assertFalse(test.confirmed.isDone());
        } finally {
            await(agent.stop("CANCEL"));
        }
    }

    private static Model speak(String text) {
        return (round, sink) -> {
            sink.accept(new Frame(1, "", false, Optional.of(new Answer(text, List.of(), false))));
            return handle(reason -> {}, completedStage(applied("model", 0)));
        };
    }

    private static ArchiveResult editArchive(ArchiveRequest request, boolean valid) {
        var rows = new ArrayList<Message>();
        for (var m : request.draft().segment()) {
            String meta = valid || m.role().equals("U") ? "{}" : "{\"version\":9}";
            rows.add(new Message(m.id(), m.role(), "saved-" + m.role(), m.calls(), m.callId(), m.deliveryId(),
                    m.version(), m.incomplete(), m.preparedText(), m.progress(), meta));
        }
        return new ArchiveResult(request.key(), rows);
    }

    @Test void asyncArchiveChangesOnlyStoredRowsAndInvalidEditFallsBackAtomically() throws Exception {
        var test = new Harness();
        var proposals = new LinkedBlockingQueue<ArchiveRequest>();
        var ports = new Bindings(test, (scope, generation) -> SessionEngine.contextWithArchive(
                min -> completedStage(new Snapshot(0, List.of(), Map.of(), Map.of(), false)),
                (round, use) -> completedStage(Stream.concat(round.view().history().stream(), round.input().stream()).toList()),
                request -> {
                    proposals.add(request);
                    return completedStage(editArchive(request, request.key().proposal() == 1));
                }, write -> {
                    test.writes.add(write);
                    var receipts = new HashMap<String, Receipt>();
                    write.parts().keySet().forEach(key -> receipts.put(key, applied(key, write.revision())));
                    return completedStage(receipts);
                }, commit -> completedStage(Map.of())), test, speak("heard"), Map.of(), Map.of(), Optional.empty());
        var agent = SessionEngine.start(DEFINITION, ports);
        try {
            var session = await(agent.openSession(SCOPE, Map.of()));
            for (int i = 1; i <= 2; i++) {
                assertEquals("COMMITTED", await(session.submit(input("user" + i)).completed()).status());
                var request = proposals.poll(2, TimeUnit.SECONDS);
                var write = test.writes.poll(2, TimeUnit.SECONDS);
                assertNotNull(write);
                assertNotNull(request);
                assertFalse(request.live().getAsBoolean());
                assertEquals(i, request.key().proposal());
                assertEquals(i - 1, request.key().baseRevision());
                assertEquals(write.commitId(), request.key().commitId());
                assertEquals("heard", test.sent.poll(2, TimeUnit.SECONDS));
                if (i == 1) {
                    assertEquals(List.of("saved-U", "saved-A"), write.segment().stream().map(Message::content).toList());
                    assertEquals("saved-U", write.parts().get("history/user1"));
                } else {
                    assertEquals(request.draft(), write);
                    assertEquals("saved-U", request.origin().history().getFirst().content());
                }
            }
        } finally {
            await(agent.stop("CANCEL"));
        }
    }

    private static Report report(ReportKind kind, String id, boolean answerable) {
        return new Report(kind, id, 1, "{}", Optional.empty(), Optional.empty(), Optional.empty(),
                SendEvidence.SENT, answerable, false);
    }
}
