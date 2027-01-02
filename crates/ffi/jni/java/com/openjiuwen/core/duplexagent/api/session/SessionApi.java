package com.openjiuwen.core.duplexagent.api.session;

import java.time.Duration;
import java.util.*;
import java.util.function.*;
import java.util.concurrent.CompletionStage;

/** 不可变的会话值和按作用域绑定的端口。回执仅确认其中指明的操作。 */
public final class SessionApi {
    private SessionApi() {}

    private static void id(String value) {
        if (value.isBlank()) throw new IllegalArgumentException("blank id");
    }

    public enum ReportKind { STARTED, ATTEMPT_FAILED, CONTROL, WORKING, COMPLETED, FAILED,
        NEEDS_INPUT, REPLY_ANSWER, REPLY_QUESTION, CANCEL_REQUESTED, CANCELLED, HANDLED_EXTERNALLY, FORCE_FINISH }
    public enum FinishScope { CALL, GROUP }
    public enum SendEvidence { NONE, NOT_SENT, NOT_EXECUTED, SENT, UNKNOWN }

    /** 仅适用于这次尚未启动的调用。策略或参数校验原因不得包含异常详情。 */
    public static final class ToolRejected extends RuntimeException {
        private final String payloadJson;
        public ToolRejected(String payloadJson) {
            super("tool rejected");
            this.payloadJson=Objects.requireNonNull(payloadJson);
        }
        public String payloadJson() { return payloadJson; }
    }

    public static final class RoundStop extends RuntimeException {
        private final Optional<Answer> safeAnswer;
        public RoundStop(String reason, Optional<Answer> safeAnswer) {
            super(Objects.requireNonNull(reason));
            this.safeAnswer = Objects.requireNonNull(safeAnswer);
        }
        public Optional<Answer> safeAnswer() { return safeAnswer; }
    }

    public record Scope(String tenantId,
            String agentId,
            String deviceId,
            String sessionId) {
        public Scope {
            SessionApi.id(tenantId);
            SessionApi.id(agentId);
            SessionApi.id(deviceId);
            SessionApi.id(sessionId);
        }
    }

    public record Definition(String agentId,
            String role,
            String configJson,
            List<String> pre,
            List<String> race) {
        public Definition {
            SessionApi.id(agentId);
            Objects.requireNonNull(role);
            Objects.requireNonNull(configJson);
            pre = List.copyOf(pre);
            race = List.copyOf(race);
            if (!Set.of("SA","DA").contains(role)) throw new IllegalArgumentException("role");
        }
    }

    /**
     * attributes 中 duplex.preemptActiveRound=false 表示立即排队但不抢占活动轮或撤销重试。省略时沿用默认策略。
     * duplex.rejoinTool 指定允许重合并的工具，只有同名且完整、未播报的终态回执才可能重新入窗。
     */
    public record Input(String inputId,
            String text,
            Optional<String> replyTo,
            Duration remaining,
            Map<String,String> attributes) {
        /** 仅允许修改业务属性，保留请求身份、路由、执行预算和内部控制字段。 */
        public static boolean editableAttribute(String key) {
            if (key == null || key.isBlank() || isReservedNamespace(key)) return false;
            return switch (key) {
                case "query","text","inputId","remaining","replyTo","agentId","sessionId","scope","deviceId",
                     "tenantId","source","generation","epoch","revision","sdkEndpoint","turnIdentity","requestWire",
                     "groupId","iteration","attempt","answeringTools","awaitingToolAnswer","annotateInterrupt",
                     "committedMatcher","committedToolCount","summary","summaryFirst","summaryPrompt",
                     "environmentPrompt" -> false;
                default -> true;
            };
        }

        private static boolean isReservedNamespace(String key) {
            if (key.startsWith("rail.")) {
                return !key.startsWith("rail.request.");
            }
            return key.startsWith("persist.") || key.startsWith("reference.")
                    || key.startsWith("env.") || key.startsWith("sdk.");
        }

        public Input {
            SessionApi.id(inputId);
            Objects.requireNonNull(text);
            Objects.requireNonNull(replyTo);
            Objects.requireNonNull(remaining);
            attributes = Map.copyOf(attributes);
            if (remaining.isNegative() || remaining.isZero()) throw new IllegalArgumentException("remaining");
            replyTo.ifPresent(SessionApi::id);
        }
    }

    public record View(Scope scope,
            long generation,
            long epoch,
            long revision,
            long definitionVersion,
            long catalogRevision,
            String source,
            String originId,
            String outputTarget,
            long segmentSeq,
            List<Message> history,
            Map<String,String> environment) {
        public View {
            Objects.requireNonNull(scope);
            Objects.requireNonNull(source);
            SessionApi.id(originId);
            Objects.requireNonNull(outputTarget);
            history = immutableHistory(history);
            environment = Map.copyOf(environment);
        }
    }

    public record Message(String id,
            String role,
            String content,
            List<Call> calls,
            Optional<String> callId,
            Optional<String> deliveryId,
            long version,
            boolean incomplete,
            Optional<String> preparedText,
            boolean progress,
            String metadataJson) {
        public Message(String id,String role,String content,List<Call> calls,Optional<String> callId,
                       Optional<String> deliveryId,long version,boolean incomplete,Optional<String> preparedText,boolean progress) {
            this(id,role,content,calls,callId,deliveryId,version,incomplete,preparedText,progress,"{}");
        }
        public Message {
            Objects.requireNonNull(metadataJson);
            SessionApi.id(id);
            Objects.requireNonNull(role);
            Objects.requireNonNull(content);
            calls = List.copyOf(calls);
            Objects.requireNonNull(callId);
            Objects.requireNonNull(deliveryId);
            Objects.requireNonNull(preparedText);
            if (!Set.of("U","A","T").contains(role) || (!role.equals("A") && (incomplete || !calls.isEmpty())))
                throw new IllegalArgumentException("message shape");
            if (progress && !role.equals("T")) throw new IllegalArgumentException("progress requires T");
            if (role.equals("T") && (callId.isEmpty() || deliveryId.isEmpty())) throw new IllegalArgumentException("T key");
        }
    }

    public record Call(String callId,
            String name,
            String argumentsJson) {
        public Call {
            SessionApi.id(callId);
            Objects.requireNonNull(name);
            Objects.requireNonNull(argumentsJson);
        }
    }

    public record Answer(String text,
            List<Call> calls,
            boolean silent,
            Map<String,String> completionMetadata) {
        public Answer(String text,List<Call> calls,boolean silent) {
            this(text,calls,silent,Map.of());
        }
        public Answer {
            completionMetadata=Map.copyOf(completionMetadata);
            Objects.requireNonNull(text);
            calls = List.copyOf(calls);
        }
    }

    public record RoundInput(View view,
            List<Message> input,
            boolean toolsAllowed,
            Duration remaining) {
        public RoundInput {
            Objects.requireNonNull(view);
            input = List.copyOf(input);
            Objects.requireNonNull(remaining);
            if (input.isEmpty()) throw new IllegalArgumentException("empty round");
        }
    }

    public record Match(String outcome,
            Optional<Answer> answer,
            Set<String> coveredIds) {
        public Match {
            Objects.requireNonNull(outcome);
            Objects.requireNonNull(answer);
            coveredIds = Set.copyOf(coveredIds);
            if (!Set.of("HIT","MISS","DENY").contains(outcome) || (outcome.equals("HIT") && answer.isEmpty()))
                throw new IllegalArgumentException("match");
        }
    }

    public record Frame(long seq,
            String textDelta,
            boolean hasToolDelta,
            Optional<Answer> finalAnswer) {
        public Frame {
            Objects.requireNonNull(textDelta);
            Objects.requireNonNull(finalAnswer);
        }
    }

    public record Policy(String executionClass,
            boolean parallelExempt,
            boolean windowEligible,
            boolean progressAllowed,
            boolean idempotent,
            int maxRetries) {
        public Policy {
            Objects.requireNonNull(executionClass);
            if (!Set.of("LONG","SHORT").contains(executionClass) || maxRetries < 0) throw new IllegalArgumentException("policy");
        }
    }

    public record Execution(Scope scope,
            String groupId,
            Call call,
            int attempt,
            String operationKey,
            long catalogRevision,
            Duration remaining,
            Optional<String> replyTo,
            boolean fromMatcher, String planSource, long generation, String policy) {
        public Execution {
            if (!Set.of("U","T").contains(planSource)) throw new IllegalArgumentException("plan source");
            Objects.requireNonNull(scope);
            SessionApi.id(groupId);
            Objects.requireNonNull(call);
            Objects.requireNonNull(operationKey);
            Objects.requireNonNull(remaining);
            Objects.requireNonNull(replyTo);
        }
    }

    public record Report(ReportKind kind,
            String deliveryId,
            long version,
            String payloadJson,
            Optional<String> preparedText,
            Optional<String> receiptId,
            Optional<FinishScope> finishScope,
            SendEvidence evidence,
            boolean answerable,
            boolean retryable) {
        /** 结果投影必须保留原注册标识和发送证据。 */
        public Report project(String body, Optional<String> prepared, Optional<String> closeScope) {
            return new Report(closeScope.isPresent() ? ReportKind.FORCE_FINISH : kind, deliveryId, version, body,
                    prepared, receiptId, closeScope.map(FinishScope::valueOf), evidence, answerable, false);
        }
        public Report {
            Objects.requireNonNull(kind);
            SessionApi.id(deliveryId);
            Objects.requireNonNull(payloadJson);
            Objects.requireNonNull(preparedText);
            Objects.requireNonNull(receiptId);
            Objects.requireNonNull(finishScope);
            Objects.requireNonNull(evidence);
            if (finishScope.isPresent() != (kind == ReportKind.FORCE_FINISH)) throw new IllegalArgumentException("scope");
            if (retryable && kind != ReportKind.ATTEMPT_FAILED) throw new IllegalArgumentException("retry");
        }
    }

    public record Target(String kind,
            String id) {
        public Target {
            Objects.requireNonNull(kind);
            SessionApi.id(id);
            if (!Set.of("INPUT","CALL","DELEGATION").contains(kind)) throw new IllegalArgumentException("target");
        }
    }

    public record Receipt(String id,
            String status,
            String reason,
            long version,
            Optional<Boolean> answeringTools) {
        public Receipt {
            SessionApi.id(id);
            Objects.requireNonNull(status);
            Objects.requireNonNull(reason);
            Objects.requireNonNull(answeringTools);
        }
    }

    public record RequestReceipt(String inputId,
            CompletionStage<Receipt> admitted,
            CompletionStage<Receipt> completed) {
        public RequestReceipt {
            SessionApi.id(inputId);
            Objects.requireNonNull(admitted);
            Objects.requireNonNull(completed);
        }
    }

    private static List<Message> immutableHistory(List<Message> rows) {
        // 只有本类创建的不可变列表可以复用，外部传入的集合必须防御性复制。
        return rows instanceof HistoryRows ? rows : List.copyOf(rows);
    }

    /** 快照按不可变块共享，追加和创建分支均不改变旧视图。 */
    private static final class HistoryRows extends AbstractList<Message> implements RandomAccess {
        private static final int BLOCK=128;
        private final Message[][] blocks;
        private final int size;

        HistoryRows(List<Message> prefix,List<Message> segment) {
            int offset=prefix.size();
            size=Math.addExact(offset,segment.size());
            int count=size==0 ? 0 : 1+(size-1)/BLOCK;
            blocks=new Message[count][];
            int shared=0;
            if (prefix instanceof HistoryRows prior) {
                shared=offset/BLOCK;
                System.arraycopy(prior.blocks,0,blocks,0,shared);
            }
            for (int i=shared;i<count;i++) {
                int start=i*BLOCK;
                var block=new Message[Math.min(BLOCK,size-start)];
                for (int j=0;j<block.length;j++) {
                    int k=start+j;
                    block[j]=k<offset ? prefix.get(k) : segment.get(k-offset);
                }
                blocks[i]=block;
            }
        }

        @Override public Message get(int index) {
            if (index < 0 || index >= size) throw new IndexOutOfBoundsException();
            return blocks[index/BLOCK][index%BLOCK];
        }
        @Override public int size() { return size; }
    }

    public record Snapshot(long revision,
            List<Message> history,
            Map<String,String> references,
            Map<String,String> environment,
            boolean degraded) {
        /** 只派生新快照，发布和持久化仍由会话负责。 */
        public Snapshot withSegment(List<Message> segment,Map<String,String> nextReferences,Map<String,String> nextEnvironment) {
            var rows=new HistoryRows(history,List.copyOf(segment));
            return new Snapshot(Math.incrementExact(revision),rows,nextReferences,nextEnvironment,degraded);
        }

        public Snapshot {
            history = immutableHistory(history);
            references = Map.copyOf(references);
            environment = Map.copyOf(environment);
        }
    }

    public record Write(Scope scope,
            String commitId,
            long expectedRevision,
            long revision,
            List<Message> segment,
            Map<String,String> parts) {
        public Write {
            Objects.requireNonNull(scope);
            SessionApi.id(commitId);
            segment = List.copyOf(segment);
            parts = Map.copyOf(parts);
        }
    }

    public record Reply(String target,
            String receiptId,
            String kind,
            String reason,
            String payloadJson) {
        public Reply {
            Objects.requireNonNull(target);
            SessionApi.id(receiptId);
            Objects.requireNonNull(kind);
            Objects.requireNonNull(reason);
            Objects.requireNonNull(payloadJson);
        }
    }

    /** 默认在用户轮提交时返回。需要确认工具续轮、输出和持久化的宿主可等关联工作结束。 */
    public enum ReceiptBoundary { COMMIT, AFTER_FOLLOW_UPS }

    public record Bindings(Hooks hooks,
            BiFunction<Scope,Long,Session.AsyncContextEngine> contextFactory,
            Output output,
            Model model,
            Map<String,Matcher> matchers,
            Map<String,Tools> executors,
            Optional<Replies> replies,
            ReceiptBoundary receiptBoundary) {
        public Bindings(Hooks hooks, BiFunction<Scope,Long,Session.AsyncContextEngine> contextFactory,
                        Output output, Model model, Map<String,Matcher> matchers, Map<String,Tools> executors,
                        Optional<Replies> replies) {
            this(hooks,contextFactory,output,model,matchers,executors,replies,ReceiptBoundary.COMMIT);
        }
        public Bindings {
            Objects.requireNonNull(receiptBoundary,"receiptBoundary");
            Objects.requireNonNull(hooks,"hooks");
            Objects.requireNonNull(contextFactory,"contextFactory");
            Objects.requireNonNull(output,"output");
            Objects.requireNonNull(model,"model");
            matchers = Map.copyOf(Objects.requireNonNull(matchers,"matchers"));
            executors = Map.copyOf(Objects.requireNonNull(executors,"executors"));
            Objects.requireNonNull(replies,"replies");
        }
    }

    public interface Agent {
        CompletionStage<Receipt> reloadDefinition(Definition definition);
        CompletionStage<Receipt> refreshCapabilities(String tenantId, String source);
        CompletionStage<Session> openSession(Scope scope, Map<String,String> initialContext);
        CompletionStage<Receipt> stop(String mode);
    }

    /** 可选的语音候选预判。正式输入统一使用 Session.submit。 */
    public interface ObservedSession extends Session {
        /** 只执行一次模型判定，读取最近提交的历史，不替换当前业务轮、不写入历史，也不执行返回的工具。 */
        CompletionStage<Answer> evaluate(Input input);
    }

    public interface Session {
        /** 每代会话独占一个上下文引擎。持久化回执不发布历史。 */
        interface AsyncContextEngine {
            String MATCHER="MATCHER", MODEL="MODEL";
            CompletionStage<Snapshot> load(long minimumRevision);
            CompletionStage<List<Message>> getContextWindow(RoundInput input,String use);
            Snapshot addMessages(Write accepted,View origin,BooleanSupplier repairAllowed,
                                 Consumer<Map<String,Receipt>> persisted);
            CompletionStage<Void> close();
        }

        RequestReceipt submit(Input input);
        CompletionStage<Receipt> cancel(Target target, String reason);
        CompletionStage<Receipt> release(String reason);
        /** 只观察本代会话的终态回执，包括空闲回收，不主动请求释放。 */
        CompletionStage<Receipt> released();
    }

    public record ArchiveKey(Scope scope, long generation, long epoch, String commitId,
                             long baseRevision, long proposal, long definitionVersion) {}
    public record ArchiveRequest(ArchiveKey key, Write draft, View origin,
                                 Duration remaining, BooleanSupplier live) {}
    public record ArchiveResult(ArchiveKey key, List<Message> segment) {
        public ArchiveResult { segment = List.copyOf(segment); }
    }
    public interface ArchiveEngine extends Session.AsyncContextEngine {
        /** 在邮箱之外编辑草稿。不得在此回调中发布或持久化消息。 */
        CompletionStage<ArchiveResult> prepareArchive(ArchiveRequest request);
        /** 同步发布已批准的完整段，持久化仅调度一次。 */
        Snapshot publishPrepared(Write approved, View origin, BooleanSupplier repairAllowed,
                                 Consumer<Map<String,Receipt>> persisted);
    }

    @FunctionalInterface
    public interface Merge<R,T,P> { T apply(R rule,T current,P patch); }

    /** 在装配 Agent 时编译类型化订阅，不暴露会话句柄。 */
    public interface Chains {
        <R,T,P> BiFunction<T,BooleanSupplier,CompletionStage<T>> chain(
                List<R> rules, Predicate<R> subscribed, Function<R,String> id, ToIntFunction<R> priority,
                BiFunction<R,T,CompletionStage<P>> invoke, Merge<R,T,P> merge, Predicate<T> stop);
    }

    /** 只读阶段上下文。提交外部副作用前必须复查 live。 */
    public record HookContext<P>(
            Scope scope, long generation, Map<String,String> metadata,
            BooleanSupplier live, P payload) {
        public HookContext {
            Objects.requireNonNull(scope);
            metadata = Map.copyOf(metadata);
            Objects.requireNonNull(live);
            Objects.requireNonNull(payload);
        }
    }

    public record InvokeEnd(Input input, Receipt terminal) {}
    public record RoundStart(View view, Duration budget) {}
    public record ModelEnd(RoundInput input, Answer answer, String prefix) {}
    public record RoundEnd(RoundInput input, Answer answer, String completion,
                           String prefix, String winner, String commit, long revision) {}
    public record ModelFaultInfo(RoundInput input, int attempt, String reason) {}
    public record FallbackInfo(View view, List<Message> input, String reason) {
        public FallbackInfo { input = List.copyOf(input); }
    }
    public interface StageHooks {
        CompletionStage<Input> beforeInvoke(HookContext<Input> ctx);
        CompletionStage<Void> afterInvoke(HookContext<InvokeEnd> ctx);
        CompletionStage<View> beforeRound(HookContext<RoundStart> ctx);
        CompletionStage<RoundInput> beforeModelCall(HookContext<RoundInput> ctx);
        CompletionStage<Answer> afterModelCall(HookContext<ModelEnd> ctx);
        CompletionStage<Answer> afterRound(HookContext<RoundEnd> ctx);
        CompletionStage<Void> onModelException(HookContext<ModelFaultInfo> ctx);
        CompletionStage<Answer> failure(HookContext<FallbackInfo> ctx);
    }
    /** 在 Hooks.bind 后解析一次。选用后该阶段不再回调旧接口。 */
    public interface StageHookProvider {
        StageHooks stageHooks();
        /** 宿主显式允许透传的业务属性，不能使用系统保留键。 */
        default Set<String> metadataKeys() { return Set.of(); }
    }

    public record ToolStart(Execution execution, Consumer<Report> local) {}
    public record ToolEnd(Execution execution, Report fact, long projectionId,
                          Consumer<Map<String,String>> effects) {}
    public record ToolFaultInfo(Execution execution, SendEvidence evidence, String reason) {}
    public record ToolConfirm(Execution execution, String delivery, long version, long projectionId,
                              Map<String,String> effects) {
        public ToolConfirm {
            effects = Collections.unmodifiableMap(new LinkedHashMap<>(effects));
        }
    }
    public record ToolRevocation(Execution execution, String delivery, long version, long projectionId) {}
    public interface StageTools {
        CompletionStage<Call> beforeToolCall(HookContext<ToolStart> ctx);
        CompletionStage<Report> afterToolCall(HookContext<ToolEnd> ctx);
        CompletionStage<Void> onToolException(HookContext<ToolFaultInfo> ctx);
        void confirm(HookContext<ToolConfirm> ctx);
        /** 只撤销对应投影的授权，不施加业务副作用。 */
        void revoke(ToolRevocation revocation);
        /** 放弃计划或工具组完全退役时清理临时绑定，不发起远端取消。 */
        default void releaseGroup(String groupId) {}
    }
    public interface StageToolProvider {
        StageTools stageTools();
    }

    public interface Hooks {
        /** 允许改写正文和业务属性。改变请求标识、路由、预算或保留属性时整次改写失效。 */
        default CompletionStage<Input> beforeInvoke(Scope scope,long generation,Input input) {
            return java.util.concurrent.CompletableFuture.completedStage(input);
        }
        default CompletionStage<Void> afterInvoke(Scope scope,long generation,Input input,Receipt terminal) {
            return java.util.concurrent.CompletableFuture.completedStage(null);
        }
        default CompletionStage<Void> onModelException(RoundInput input,int attempt,String reason) {
            return java.util.concurrent.CompletableFuture.completedStage(null);
        }
        default void bind(Chains chains) {}
        default CompletionStage<View> beforeRound(View view, Duration budget, BooleanSupplier live) {
            return beforeRound(view);
        }
        default CompletionStage<RoundInput> beforeModelCall(RoundInput input, BooleanSupplier live) {
            return beforeModelCall(input);
        }
        default CompletionStage<Answer> afterModelCall(RoundInput input, Answer answer, String prefix, BooleanSupplier live) {
            return afterModelCall(input,answer);
        }
        default CompletionStage<Answer> afterRound(RoundInput input, Answer answer, String completion,
                                                    String prefix,String winner,String commit,long revision,BooleanSupplier live) {
            return afterRound(input,answer,completion);
        }
        CompletionStage<View> beforeRound(View view);
        CompletionStage<RoundInput> beforeModelCall(RoundInput request);
        CompletionStage<Answer> afterModelCall(RoundInput request, Answer answer);
        CompletionStage<Answer> afterRound(RoundInput request, Answer answer, String completion);
        CompletionStage<Answer> failure(View view, List<Message> input, String reason);
    }

    public interface Matcher {
        CompletionStage<Match> match(RoundInput request);
    }

    public interface Model {
        Handle generate(RoundInput request, FrameSink sink);
    }

    public interface FrameSink {
        Receipt accept(Frame frame);
        Receipt fail(String reason, boolean retryable);
    }

    public interface Tools {
        default CompletionStage<Void> onToolException(Execution execution,SendEvidence evidence,String reason) {
            return java.util.concurrent.CompletableFuture.completedStage(null);
        }
        CompletionStage<Map<String,Policy>> refresh(String tenantId, String source);
        CompletionStage<Call> beforeToolCall(Execution execution);
        default CompletionStage<Call> beforeToolCall(Execution execution,BooleanSupplier live,Consumer<Report> local) {
            return beforeToolCall(execution);
        }
        default CompletionStage<Report> afterToolCall(Execution execution,Report fact,BooleanSupplier live,
                                                       Consumer<Map<String,String>> effects) {
            return java.util.concurrent.CompletableFuture.completedStage(fact);
        }
        default void confirm(Execution execution,String delivery,long version,Map<String,String> effects) {}
        Handle execute(Execution execution, BoundCall bound);
        default Optional<ToolCompletion> completionObserver() { return Optional.empty(); }
    }

    /** 邮箱外通知已接收的 COMPLETED 或 FAILED 结果，此端口不能调度任务或访问历史。 */
    @FunctionalInterface
    public interface ToolCompletion {
        void accepted(String groupId,String callId,int attempt,long version);
    }

    public interface BoundCall {
        Receipt report(Report report);
    }

    public interface Handle {
        void cancel(String reason);
        /**
         * STOPPED 或 APPLIED 表示物理任务已经停止，NOT_STARTED 表示尚未启动。
         * 仅请求取消或结果未知时，不能释放预留的执行容量。
         */
        CompletionStage<Receipt> stopped();
    }

    public interface Output {
        CompletionStage<Receipt> send(View view, long seq, String text);
        /**
         * 按顺序结束已提交的文本段。刷新传输尾部时应避免重放文本。
         * 游标记录已授权分片数，独立于技术故障的 end() 回调。
         */
        default CompletionStage<Receipt> seal(View view, long cursor, String completion) {
            return java.util.concurrent.CompletableFuture.completedStage(
                    new Receipt(view.originId(), "APPLIED", completion, view.revision(), Optional.empty()));
        }
        CompletionStage<Receipt> end(View view, String reason);
    }

    public interface Replies {
        CompletionStage<Receipt> reply(Reply reply);
    }

}
