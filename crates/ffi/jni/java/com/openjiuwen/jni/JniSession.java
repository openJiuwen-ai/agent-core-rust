package com.openjiuwen.jni;

import com.google.gson.*;
import com.google.gson.reflect.TypeToken;
import com.google.gson.stream.JsonReader;
import com.google.gson.stream.JsonToken;
import com.google.gson.stream.JsonWriter;
import com.openjiuwen.core.duplexagent.api.session.SessionApi.*;

import java.io.IOException;
// ANDROID_PROFILE_BEGIN:session
import java.lang.ref.Cleaner;
import java.lang.ref.Reference;
// ANDROID_PROFILE_END
import java.lang.reflect.ParameterizedType;
import java.time.Duration;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.*;
import java.util.function.Consumer;
import java.util.function.Function;

/** 会话和协议共用的内部 JNI 边界。句柄是有类型检查的编号，不是 native 地址。 */
public final class JniSession {
    private JniSession() {}

    static {
        NativeLibLoader.load();
    }

    private static final Gson JSON = new GsonBuilder().disableHtmlEscaping().serializeNulls()
            .setObjectToNumberStrategy(ToNumberPolicy.LONG_OR_DOUBLE)
            .registerTypeAdapterFactory(new OptionalFactory())
            .registerTypeAdapter(Duration.class, new DurationAdapter()).create();

    // ANDROID_PROFILE_BEGIN:session
    /** 只在关联对象不再使用时回收。Agent.stop 和 Session.release 仍负责业务收尾。 */
    public abstract static class Resource {
        private static final Cleaner CLEANER = Cleaner.create();
        private final long id;
        private final Cleaner.Cleanable cleaner;

        protected Resource(long id) {
            this.id = id;
            this.cleaner = CLEANER.register(this, () -> dispose(id));
        }

        protected final long id() { return id; }
        protected final void drop() { cleaner.clean(); }

        // Rust 在 native 入口取得共享引用。确保 Cleaner 不会在参数编码期间抢先回收句柄。
        protected final <T> T sync(String operation, Object params, Class<T> type) {
            try {
                return JniSession.sync(id, operation, params, type);
            } finally {
                Reference.reachabilityFence(this);
            }
        }

        protected final <T> CompletableFuture<T> request(String operation, Object params, Class<T> type) {
            return request(operation, params, null, type);
        }

        protected final <T> CompletableFuture<T> request(String operation, Object params, Port callback, Class<T> type) {
            try {
                return JniSession.request(id, operation, params, callback, type);
            } finally {
                Reference.reachabilityFence(this);
            }
        }
    }

    // ANDROID_PROFILE_END
    /** 由持有 SDK 绑定的 Java 对象实现。同步调用必须返回已完成的阶段。 */
    @FunctionalInterface
    public interface Port {
        CompletionStage<?> call(long ticket, String operation, JsonObject data) throws Exception;
    }

    /** 保持 Optional.empty 与空字符串的差异，不对 JDK 私有字段做反射。 */
    private static final class OptionalFactory implements TypeAdapterFactory {
        @Override
        public <T> TypeAdapter<T> create(Gson gson, TypeToken<T> type) {
            if (type.getRawType() != Optional.class) return null;
            var parameter = type.getType() instanceof ParameterizedType p
                    ? p.getActualTypeArguments()[0] : Object.class;
            @SuppressWarnings("unchecked")
            TypeAdapter<Object> item = (TypeAdapter<Object>) gson.getAdapter(TypeToken.get(parameter));
            return new TypeAdapter<>() {
                @SuppressWarnings("unchecked")
                @Override public T read(JsonReader in) throws IOException {
                    if (in.peek() == JsonToken.NULL) {
                        in.nextNull();
                        return (T) Optional.empty();
                    }
                    return (T) Optional.ofNullable(item.read(in));
                }
                @Override public void write(JsonWriter out, T value) throws IOException {
                    var option = (Optional<?>) value;
                    if (option == null || option.isEmpty()) out.nullValue();
                    else item.write(out, option.get());
                }
            };
        }
    }

    private static final class DurationAdapter implements JsonSerializer<Duration>, JsonDeserializer<Duration> {
        @Override public JsonElement serialize(Duration value, java.lang.reflect.Type t, JsonSerializationContext c) {
            var json = new JsonObject();
            json.addProperty("secs", value.getSeconds());
            json.addProperty("nanos", value.getNano());
            return json;
        }
        @Override public Duration deserialize(JsonElement value, java.lang.reflect.Type t, JsonDeserializationContext c) {
            var json = value.getAsJsonObject();
            return Duration.ofSeconds(json.get("secs").getAsLong(), json.get("nanos").getAsInt());
        }
    }

    public static String encode(Object value) { return JSON.toJson(value); }
    public static <T> T decode(String value, Class<T> type) { return JSON.fromJson(value, type); }
    public static <T> T read(JsonObject data, String key, Class<T> type) {
        return JSON.fromJson(data.get(key), type);
    }

    // ANDROID_PROFILE_BEGIN:session
    public static long create(String kind, Port callback, Object params) {
        return allocate(kind, callback, encode(params));
    }

    /** 子资源取得共享引用前保持父句柄有效，支持以临时对象直接构造协议适配器。 */
    public static long create(String kind, Port callback, Object params, Resource parent) {
        try {
            return create(kind, callback, params);
        } finally {
            Reference.reachabilityFence(parent);
        }
    }

    // ANDROID_PROFILE_END
    /** 同步入口只用于状态查询、事件投递和无阻塞的编解码。 */
    public static <T> T sync(long id, String operation, Object params, Class<T> type) {
        return decode(invoke(id, operation, encode(params)), type);
    }

    public static <T> CompletableFuture<T> request(long id, String operation, Object params, Class<T> type) {
        return request(id, operation, params, null, type);
    }

    public static <T> CompletableFuture<T> request(long id, String operation, Object params, Port port, Class<T> type) {
        var result = new CompletableFuture<String>();
        run(id, operation, encode(params), port, result);
        return result.thenApply(body -> decode(body, type));
    }

    /** 在指定会话代上绑定本次输入。原始 PCM 和选项只提供给本地模型端口。 */
    public static Input bind(long session, String turn, String message, byte[] pcm, String config,
                             Function<String,String> observer) {
        return bind(session, turn, message, pcm, config, observer, null);
    }

    /** 拒识器只参与绑定语音的正式轮。JNI 入参不携带模型结果，仲裁完全由会话引擎负责。 */
    public static Input bind(long session, String turn, String message, byte[] pcm, String config,
                             Function<String,String> observer, Matcher rejector) {
        Port port = pcm != null && rejector != null ? matcherPort(rejector) : null;
        return decode(bindNative(session, turn, message, pcm, config, observer, port), Input.class);
    }

    /** 只读判定只收最终帧。取消返回的 future 时一并撤回原生模型任务。 */
    public static CompletableFuture<Answer> evaluate(long session, Input input) {
        var result = new CompletableFuture<String>();
        long ticket = evaluateNative(session, encode(input), result);
        var answer = result.thenApply(body -> decode(body, Answer.class));
        answer.whenComplete((value, error) -> {
            if (answer.isCancelled()) discard(ticket);
        });
        return answer;
    }

    private static Port matcherPort(Matcher matcher) {
        return (ticket, operation, data) -> {
            var task = matcher.match(read(data, "round", RoundInput.class)).toCompletableFuture();
            onCancel(ticket, reason -> task.cancel(false));
            return task;
        };
    }

    public static RequestReceipt submit(long session, Input input, long ingress, String link, Consumer<Reply> receiver) {
        var admitted = new CompletableFuture<String>();
        var completed = new CompletableFuture<String>();
        submitNative(session, encode(input), ingress, link,
                receiver == null ? null : body -> receiver.accept(decode(body, Reply.class)), admitted, completed);
        return new RequestReceipt(input.inputId(),
                admitted.thenApply(body -> decode(body, Receipt.class)),
                completed.thenApply(body -> decode(body, Receipt.class)));
    }

    // ANDROID_PROFILE_BEGIN:session
    /** 在 Java 侧拿到物理任务后才安装取消回调，Rust 会补发提前到达的取消。 */
    public static CompletionStage<Receipt> track(long ticket, Handle handle) {
        onCancel(ticket, handle::cancel);
        return handle.stopped();
    }
    // ANDROID_PROFILE_END

    private static String failure(Throwable error) {
        while ((error instanceof CompletionException || error instanceof ExecutionException) && error.getCause() != null)
            error = error.getCause();
        var value = new JsonObject();
        value.addProperty("reason", error.getMessage() == null ? error.getClass().getSimpleName() : error.getMessage());
        if (error instanceof ToolRejected rejected) value.addProperty("rejected", rejected.payloadJson());
        if (error instanceof RoundStop stop) {
            value.addProperty("stop", true);
            stop.safeAnswer().ifPresent(answer -> value.add("safe", JSON.toJsonTree(answer)));
        }
        return value.toString();
    }

    // JNI 线程不等待 CompletionStage；阶段结束时归还单次调用的票据。
    private static void dispatch(Port port, long ticket, String operation, String body) {
        try {
            port.call(ticket, operation, JsonParser.parseString(body).getAsJsonObject()).whenComplete((value, error) -> {
                try {
                    if (error == null) respond(ticket, true, encode(value));
                    else respond(ticket, false, failure(error));
                } catch (Throwable invalid) {
                    respond(ticket, false, failure(invalid));
                }
            });
        } catch (Throwable error) {
            respond(ticket, false, failure(error));
        }
    }

    // ANDROID_PROFILE_BEGIN:session
    private static String dispatchNow(Port port, String operation, String body) {
        try {
            var stage = port.call(0, operation, JsonParser.parseString(body).getAsJsonObject()).toCompletableFuture();
            if (!stage.isDone()) throw new IllegalStateException("asynchronous result for " + operation);
            return encode(Map.of("value", JSON.toJsonTree(stage.join())));
        } catch (Throwable error) {
            return failure(error);
        }
    }

    // ANDROID_PROFILE_END
    private static void finish(CompletableFuture<String> result, boolean success, String value) {
        if (success) result.complete(value);
        else result.completeExceptionally(new IllegalStateException(value));
    }

    // ANDROID_PROFILE_BEGIN:session
    private static native long allocate(String kind, Port port, String data);
    // ANDROID_PROFILE_END
    public static void discard(long id) { dispose(id); }
    /** 绑定本地实例的历史存储和只读转写解析器，必须在首个会话打开前调用。 */
    public static native void historyStore(String handle,
            com.openjiuwen.core.session.checkpointer.Checkpointer store,
            java.util.function.BiFunction<String,String,String> texts);

    private static native String bindNative(long session, String turn, String message, byte[] pcm,
                                            String config, Function<String,String> observer, Port matcher);
    private static native long evaluateNative(long session, String input, CompletableFuture<String> result);
    private static native void dispose(long id);
    private static native String invoke(long id, String operation, String data);
    private static native void run(long id, String operation, String data, Port port, CompletableFuture<String> result);
    private static native void submitNative(long session, String input, long ingress, String link,
                                           Consumer<String> receiver, CompletableFuture<String> admitted,
                                           CompletableFuture<String> completed);
    private static native void respond(long ticket, boolean success, String body);
    // ANDROID_PROFILE_BEGIN:session
    public static native boolean live(long ticket);
    // ANDROID_PROFILE_END
    public static native void onCancel(long ticket, Consumer<String> action);

}
