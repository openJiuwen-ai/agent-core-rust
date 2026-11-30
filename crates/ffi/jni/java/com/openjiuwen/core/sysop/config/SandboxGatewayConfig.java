/*
 * agent-core-rust — API compatible with agent-core-java (0.1.12)
 *
 * Minimal SandboxGatewayConfig. agent-core-java's version pulls in the full
 * sandbox subsystem (SandboxIsolationConfig, SandboxLauncherConfig, container
 * scopes, auth). The slim rust jar does NOT implement sandbox mode —
 * jiuwen_sa_java only ever uses OperationMode.LOCAL — so this class exists
 * solely so SysOperationCard (which declares a `gatewayConfig` field for the
 * SANDBOX case) compiles and remains API-shaped like agent-core-java.
 *
 * The sandbox-only sub-configs are kept as opaque Object fields to avoid
 * dragging in the sandbox runtime tree. LOCAL-mode callers never touch them.
 */

package com.openjiuwen.core.sysop.config;

import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.NoArgsConstructor;

import java.util.HashMap;
import java.util.Map;

/**
 * Sandbox gateway configuration (slim — sandbox mode not implemented in rust jar).
 */
@Data
@Builder
@NoArgsConstructor
@AllArgsConstructor
public class SandboxGatewayConfig {

    /** Isolation/naming strategy (opaque — sandbox subsystem not ported). */
    @Builder.Default
    private Object isolation = null;

    /** Sandbox launcher config (opaque — sandbox subsystem not ported). */
    private Object launcherConfig;

    /** Unified timeout in seconds (request + readiness). */
    @Builder.Default
    private int timeoutSeconds = 30;

    /** Authentication HTTP headers. */
    @Builder.Default
    private Map<String, String> authHeaders = new HashMap<>();

    /** Authentication query parameters. */
    @Builder.Default
    private Map<String, String> authQueryParams = new HashMap<>();
}
