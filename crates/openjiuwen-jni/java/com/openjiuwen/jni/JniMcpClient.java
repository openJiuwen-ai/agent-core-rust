package com.openjiuwen.jni;

import com.fasterxml.jackson.core.type.TypeReference;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.PropertyNamingStrategies;
import com.fasterxml.jackson.databind.json.JsonMapper;
import com.openjiuwen.core.foundation.tool.mcp.McpClient;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.foundation.tool.mcp.McpToolCard;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskClientCapabilities;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskRpcSteps;
import com.openjiuwen.core.foundation.tool.mcp.task.McpTaskState;
import io.modelcontextprotocol.spec.McpSchema;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * JNI-backed MCP client — bridges to the Rust {@code StdioMcpClient}
 * (rmcp-based stdio transport) via native methods on {@code com.openjiuwen.jni}.
 *
 * <p>Replaces {@code StubMcpClient} on the rust backend: each {@link McpClient}
 * method delegates to a native call that {@code block_on}s the matching async
 * Rust method on the shared tokio runtime. The Rust side owns the child
 * process (npx/uvx/binary) and the rmcp session; Java only holds the
 * {@code long handle} into the Rust registry.
 *
 * <p>JSON at the boundary:
 * <ul>
 *   <li>{@code nativeCreate(configJson)} — config serialized from {@link McpServerConfig}</li>
 *   <li>{@code nativeListTools} → JSON array of {@link McpToolCard}-shaped objects</li>
 *   <li>{@code nativeCallTool} → JSON-encoded result (text string or placeholder)</li>
 * </ul>
 *
 * <p>Lifecycle: {@link #destroy()} (or JVM shutdown hook) must drop the handle
 * so Rust kills the child subprocess.
 */
public class JniMcpClient implements McpClient, McpTaskClientCapabilities {

    private static final Logger log = LoggerFactory.getLogger(JniMcpClient.class);
    /**
     * SNAKE_CASE strategy: java fields (serverId/inputParams) serialize to the
     * rust snake_case wire contract (server_id/input_params) and back — one
     * uniform config for the whole MCP bridge, no per-field @JsonProperty.
     */
    private static final ObjectMapper MAPPER = JsonMapper.builder()
            .propertyNamingStrategy(PropertyNamingStrategies.SNAKE_CASE)
            .build();

    /** Default no-timeout sentinel mirroring {@link McpServerConfig#NO_TIMEOUT}. */
    private static final float NO_TIMEOUT = -1.0f;

    static {
        NativeLibLoader.load();
    }

    private final long handle;
    private final String serverPath;
    private final String serverName;

    public JniMcpClient(McpServerConfig config) {
        String cfgJson;
        try {
            cfgJson = MAPPER.writeValueAsString(config);
        } catch (Exception e) {
            throw new IllegalArgumentException("Failed to serialize McpServerConfig", e);
        }
        this.handle = nativeCreate(cfgJson);
        if (this.handle == 0) {
            throw new RuntimeException("JniMcpClient.nativeCreate returned 0 (config parse failed in Rust) for server: "
                    + config.getServerName());
        }
        this.serverPath = config.getServerPath();
        this.serverName = config.getServerName();
        log.debug("JniMcpClient created: server='{}' handle={}", serverName, handle);
    }

    // --- native methods (registered by Rust JNI_OnLoad) ---

    private native long nativeCreate(String configJson);
    private native boolean nativeConnect(long handle, int retryTimes, float timeout);
    private native boolean nativeDisconnect(long handle, float timeout);
    private native String nativeListTools(long handle, float timeout);
    private native String nativeCallTool(long handle, String toolName, String argsJson, float timeout);
    private native String nativeSendCustomRequest(long handle, String method, String paramsJson, float timeout);
    private native void nativeDestroy(long handle);

    // --- McpClient implementation ---

    @Override
    public boolean connect(int retryTimes, float timeout) throws Exception {
        log.debug("connect: server='{}' retries={} timeout={}", serverName, retryTimes, timeout);
        return nativeConnect(handle, retryTimes, timeout);
    }

    @Override
    public boolean disconnect(float timeout) throws Exception {
        log.debug("disconnect: server='{}'", serverName);
        return nativeDisconnect(handle, timeout);
    }

    @Override
    public List<Object> listTools(float timeout) throws Exception {
        String json = nativeListTools(handle, timeout);
        if (json == null || json.isEmpty()) {
            return List.of();
        }
        // Rust returns either a JSON array of McpToolCard, or a JSON string
        // error message. Detect array vs string.
        String trimmed = json.trim();
        if (trimmed.startsWith("[")) {
            List<McpToolCard> cards = MAPPER.readValue(trimmed, new TypeReference<List<McpToolCard>>() {});
            // Return as List<Object> per the interface contract (callers cast).
            return List.copyOf(cards);
        }
        // Error string from Rust — surface as exception.
        String errMsg = MAPPER.readValue(trimmed, String.class);
        throw new RuntimeException("MCP listTools failed for server '" + serverName + "': " + errMsg);
    }

    @Override
    @SuppressWarnings("unchecked")
    public Object callTool(String toolName, Map<String, Object> arguments, float timeout) throws Exception {
        String argsJson = arguments != null ? MAPPER.writeValueAsString(arguments) : "{}";
        String json = nativeCallTool(handle, toolName, argsJson, timeout);
        if (json == null) {
            return null;
        }
        String trimmed = json.trim();
        // Rust returns either a JSON-encoded McpToolResult (string value) or
        // a JSON string error. Parse: a JSON string scalar → extract the text.
        Object parsed = MAPPER.readValue(trimmed, Object.class);
        if (parsed instanceof String s) {
            return s;
        }
        return parsed;
    }

    @Override
    public Optional<Object> getToolInfo(String toolName, float timeout) throws Exception {
        List<Object> tools = listTools(timeout);
        for (Object t : tools) {
            if (t instanceof McpToolCard c && c.getName() != null && c.getName().equals(toolName)) {
                return Optional.of(c);
            }
        }
        return Optional.empty();
    }

    @Override
    public String getServerPath() {
        return serverPath != null ? serverPath : "";
    }

    /**
     * Send an arbitrary MCP JSON-RPC request and return the raw parsed response.
     *
     * <p>Used by MCP extension methods (e.g. {@code tasks/get}, {@code tasks/update},
     * {@code tasks/result}, or a task-augmented {@code tools/call} carrying
     * {@code _meta} and a {@code task} field). The core does NOT interpret task
     * semantics — an extension adapter builds the {@code params} payload per the
     * MCP spec and parses the returned JSON itself. This keeps core free of any
     * extension types (no dependency on CockpitMcpClientCapabilities), while still
     * letting the host route task RPC through the Rust rmcp kernel.
     *
     * @param method the JSON-RPC method name (e.g. {@code "tasks/get"})
     * @param params the request params as a Map (serialized to JSON); {@code null} → no-params request
     * @param timeout seconds ({@code -1} = no timeout)
     * @return the raw response parsed to a Java Object (Map / List / scalar), or {@code null}
     * @throws Exception on serialization or Rust-side transport error
     */
    public Object sendCustomRequest(String method, Map<String, Object> params, float timeout) throws Exception {
        String paramsJson = params != null ? MAPPER.writeValueAsString(params) : "{}";
        String json = nativeSendCustomRequest(handle, method, paramsJson, timeout);
        if (json == null) {
            return null;
        }
        return MAPPER.readValue(json.trim(), Object.class);
    }

    // --- McpTaskClientCapabilities implementation (mcp.task direct connection) ---
    //
    // Replaces the former RustTaskMcpClient reflection wrapper. This client
    // already exposes sendCustomRequest (routing through the Rust rmcp kernel),
    // so it implements the task-RPC capabilities directly - no reflective shim,
    // no ResourceMgr.MCP_TOOL_WRAPPER wrapping. Task payload construction and
    // state parsing reuse McpTaskRpcSteps, so the wire shape is identical to
    // SdkMcpClient and the former wrapper.

    @Override
    @SuppressWarnings("unchecked")
    public Object callTool(String toolName, Map<String, Object> arguments,
                           Map<String, Object> meta, float timeout) throws Exception {
        Map<String, Object> params = McpTaskRpcSteps.taskToolCallParams(
                toolName, arguments, meta);
        Map<String, Object> response = send("tools/call", params, timeout);
        if (McpTaskRpcSteps.isDirectToolResult(response)) {
            return response;
        }
        McpTaskState state = McpTaskRpcSteps.parseTaskState(response);
        return state.finalResult();
    }

    @Override
    public McpTaskState createTask(String toolName, Map<String, Object> arguments,
                                   Map<String, Object> meta, float timeout) throws Exception {
        Map<String, Object> params = McpTaskRpcSteps.taskToolCallParams(
                toolName, arguments, meta);
        Map<String, Object> response = send("tools/call", params, timeout);
        if (McpTaskRpcSteps.isDirectToolResult(response)) {
            return McpTaskRpcSteps.directToolResultAsCompletedState(response);
        }
        return McpTaskRpcSteps.parseTaskState(response);
    }

    @Override
    public McpTaskState getTask(String taskId) throws Exception {
        Map<String, Object> response = send("tasks/get",
                McpTaskRpcSteps.getTaskParams(taskId), NO_TIMEOUT);
        return McpTaskRpcSteps.parseTaskState(response);
    }

    @Override
    public McpTaskState submitTaskResult(String taskId, Map<String, Object> responsePayload) throws Exception {
        send("tasks/update",
                McpTaskRpcSteps.taskUpdateParams(taskId, responsePayload), NO_TIMEOUT);
        return getTask(taskId);
    }

    @Override
    public McpSchema.CallToolResult fetchFinalResult(String taskId) throws Exception {
        Map<String, Object> response = send("tasks/result",
                McpTaskRpcSteps.taskResultParams(taskId), NO_TIMEOUT);
        return McpTaskRpcSteps.toCallToolResult(response);
    }

    /**
     * Send an mcp.task JSON-RPC request via {@link #sendCustomRequest} and
     * normalize the response to a plain Map (mirrors the former
     * RustTaskMcpClient reflection path, but calls the public
     * {@code sendCustomRequest} directly - no reflection).
     */
    private Map<String, Object> send(String method, Map<String, Object> params, float timeout)
            throws Exception {
        Object result = sendCustomRequest(method, params, timeout);
        if (result == null) {
            return Map.of();
        }
        if (result instanceof Map<?, ?> map) {
            return McpTaskRpcSteps.toPlainMap(map);
        }
        return McpTaskRpcSteps.toPlainMap(result);
    }

    /** Drop the Rust handle — kills the child subprocess. Idempotent. */
    public void destroy() {
        if (handle != 0) {
            nativeDestroy(handle);
            log.debug("destroyed: server='{}' handle={}", serverName, handle);
        }
    }
}
