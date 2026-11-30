package com.openjiuwen.jni;

import com.fasterxml.jackson.core.type.TypeReference;
import com.openjiuwen.core.common.schema.BridgeMappers;
import com.openjiuwen.core.foundation.tool.mcp.McpClient;
import com.openjiuwen.core.foundation.tool.mcp.McpServerConfig;
import com.openjiuwen.core.foundation.tool.mcp.McpToolCard;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * JNI-backed MCP transport client — one handle per MCP server into the Rust
 * rmcp kernel ({@code MCP_REGISTRY}).
 *
 * <p>Tool execution for the duplex rust path is registered separately via
 * {@link JniRunnerMcp#nativeRegisterMcpTools(long, String, String)} so Rust
 * {@code DuplexAbilityManager} can wrap native {@code McpTool} →
 * {@code AsyncMcpTool}. This class only owns connect/list/call lifecycle.
 */
public class JniMcpClient implements McpClient {

    private static final Logger log = LoggerFactory.getLogger(JniMcpClient.class);

    /** Default no-timeout sentinel mirroring {@link McpServerConfig#NO_TIMEOUT}. */
    private static final float NO_TIMEOUT = -1.0f;

    private static final String REQUEST_TIMEOUT_PROPERTY = "openjiuwen.mcp.request-timeout-seconds";
    private static final long DEFAULT_REQUEST_TIMEOUT_SECONDS = 45L;

    static {
        NativeLibLoader.load();
        // Push the -D system property override into the rust core request
        // timeout (env fallback stays for non-JVM deployments). Guarded so a
        // pure-Java classpath never fails to load.
        try {
            nativeSetMcpRequestTimeoutSeconds(resolveRequestTimeoutSeconds());
        } catch (UnsatisfiedLinkError ignored) {
            // Pure-Java / non-JNI embedding.
        }
    }

    private static native void nativeSetMcpRequestTimeoutSeconds(long seconds);

    private static long resolveRequestTimeoutSeconds() {
        String configured = System.getProperty(REQUEST_TIMEOUT_PROPERTY);
        if (configured != null && !configured.isBlank()) {
            try {
                long seconds = Long.parseLong(configured.trim());
                if (seconds > 0) {
                    return seconds;
                }
            } catch (NumberFormatException ignored) {
                // fall through
            }
        }
        return DEFAULT_REQUEST_TIMEOUT_SECONDS;
    }

    private final long handle;
    private final String serverPath;
    private final String serverName;

    public JniMcpClient(McpServerConfig config) {
        String cfgJson;
        try {
            cfgJson = BridgeMappers.SNAKE.writeValueAsString(config);
        } catch (com.fasterxml.jackson.core.JsonProcessingException e) {
            throw new IllegalArgumentException("Failed to serialize McpServerConfig", e);
        }
        this.handle = nativeCreate(cfgJson);
        if (this.handle == 0) {
            throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.COMMON_JSON_EXECUTION_PROCESS_ERROR,
                    "JniMcpClient.nativeCreate returned 0 (config parse or client construction failed in Rust) for server: " + config.getServerName(), null, null, java.util.Map.of());
        }
        this.serverPath = config.getServerPath();
        this.serverName = config.getServerName();
        log.debug("JniMcpClient created: server='{}' handle={}", serverName, handle);
    }

    /** Rust {@code MCP_REGISTRY} handle — used by {@link JniRunnerMcp#nativeRegisterMcpTools}. */
    public long getHandle() {
        return handle;
    }

    private native long nativeCreate(String configJson);
    private native boolean nativeConnect(long handle, int retryTimes, float timeout);
    private native boolean nativeDisconnect(long handle, float timeout);
    private native String nativeListTools(long handle, float timeout);
    private native String nativeCallTool(long handle, String toolName, String argsJson, float timeout);
    private native void nativeDestroy(long handle);

    @Override
    public boolean connect(int retryTimes, float timeout) throws java.io.IOException {
        log.debug("connect: server='{}' retries={} timeout={}", serverName, retryTimes, timeout);
        return nativeConnect(handle, retryTimes, timeout);
    }

    @Override
    public boolean disconnect(float timeout) throws java.io.IOException {
        log.debug("disconnect: server='{}'", serverName);
        return nativeDisconnect(handle, timeout);
    }

    @Override
    public List<Object> listTools(float timeout) throws java.io.IOException {
        String json = nativeListTools(handle, timeout);
        if (json == null || json.isEmpty()) {
            return List.of();
        }
        String trimmed = json.trim();
        if (trimmed.startsWith("[")) {
            List<McpToolCard> cards = BridgeMappers.SNAKE.readValue(trimmed, new TypeReference<List<McpToolCard>>() {});
            return List.copyOf(cards);
        }
        String errMsg = BridgeMappers.SNAKE.readValue(trimmed, String.class);
        throw com.openjiuwen.core.common.exception.ErrorHelper.buildError(com.openjiuwen.core.common.exception.StatusCode.ERROR,
                "MCP listTools failed for server '" + serverName + "': " + errMsg, null, null, java.util.Map.of());
    }

    @Override
    @SuppressWarnings("unchecked")
    public Object callTool(String toolName, Map<String, Object> arguments, float timeout) throws java.io.IOException {
        String argsJson = arguments != null ? BridgeMappers.SNAKE.writeValueAsString(arguments) : "{}";
        String json = nativeCallTool(handle, toolName, argsJson, timeout);
        if (json == null) {
            return null;
        }
        String trimmed = json.trim();
        Object parsed = BridgeMappers.SNAKE.readValue(trimmed, Object.class);
        if (parsed instanceof String s) {
            return s;
        }
        return parsed;
    }

    @Override
    public Optional<Object> getToolInfo(String toolName, float timeout) throws java.io.IOException {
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

    /** Drop the Rust handle — kills the child subprocess. Idempotent. */
    public void destroy() {
        if (handle != 0) {
            nativeDestroy(handle);
            log.debug("destroyed: server='{}' handle={}", serverName, handle);
        }
    }
}
