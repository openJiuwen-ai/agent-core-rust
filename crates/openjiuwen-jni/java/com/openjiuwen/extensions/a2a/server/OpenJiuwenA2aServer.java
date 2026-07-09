/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.extensions.a2a.server;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.openjiuwen.extensions.a2a.common.A2aConstants;
import com.openjiuwen.jni.JniA2aServer;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * openJiuwen A2A server - thin Java shell over the Rust
 * {@code extension::a2a::server} (a2a-server-lf / axum JSON-RPC).
 *
 * <p>Java holds only the {@link A2aAgentHandler} (agent invoke/stream/cancel
 * logic); all A2A wire protocol - AgentCard publishing, JSON-RPC routing,
 * streaming framing, task store, artifact {@code _chunk}/{@code _result}
 * convention - lives in Rust and is reached through {@link JniA2aServer}.
 *
 * <p>This replaces the old sdk-based assembly
 * ({@code OpenJiuwenA2aRequestHandler}/{@code JsonRpcTransportWrapper}/
 * {@code registry}/{@code transport}); those heavy classes are gone.
 *
 * <h2>Usage</h2>
 * <pre>
 *   A2aAgentHandler handler = new MyMediaHandler();   // getAgentName/stream/cancel
 *   OpenJiuwenA2aServer server = OpenJiuwenA2aServer.builder(handler)
 *       .host("127.0.0.1")
 *       .port(9998)
 *       .build();
 *   server.start();   // returns once the axum listener is bound
 *   ...
 *   server.stop();    // graceful shutdown
 * </pre>
 *
 * <p>The published AgentCard's JSON-RPC endpoint defaults to
 * {@code http://<host>:<port>/a2a/jsonrpc/} (trailing slash, matching the
 * nav/pc convention and the Rust client's endpoint URL). Override with
 * {@link Builder#endpoint(String)} if you serve behind a proxy.
 */
public class OpenJiuwenA2aServer {

    private static final Logger LOG = LoggerFactory.getLogger(OpenJiuwenA2aServer.class);
    private static final ObjectMapper MAPPER = new ObjectMapper();

    private final JniA2aServer jniServer;
    private final String endpoint;
    private final String agentName;

    private OpenJiuwenA2aServer(JniA2aServer jniServer, String endpoint, String agentName) {
        this.jniServer = jniServer;
        this.endpoint = endpoint;
        this.agentName = agentName;
    }

    /** The JSON-RPC endpoint URL clients should use. */
    public String getEndpoint() {
        return endpoint;
    }

    /** The agent name (from the card / handler). */
    public String getAgentName() {
        return agentName;
    }

    /** Bind the axum listener and start serving. Returns once bound. */
    public void start() {
        jniServer.start();
        LOG.info("openJiuwen A2A server '{}' serving at {}", agentName, endpoint);
    }

    /** Graceful shutdown - drains in-flight requests then stops. Idempotent. */
    public void stop() {
        jniServer.stop();
    }

    /** The Rust server handle (0 when not started / already stopped). */
    public long getHandle() {
        return jniServer.getHandle();
    }

    public static Builder builder(A2aAgentHandler handler) {
        return new Builder(handler);
    }

    /** Fluent builder for {@link OpenJiuwenA2aServer}. */
    public static final class Builder {
        private final A2aAgentHandler handler;
        private String host = "127.0.0.1";
        private int port = -1;
        private String endpoint;
        private String name;
        private String description;
        private String version = A2aConstants.DEFAULT_VERSION;
        private List<Skill> skills = List.of();

        private Builder(A2aAgentHandler handler) {
            if (handler == null) {
                throw new IllegalArgumentException("A2aAgentHandler is required");
            }
            this.handler = handler;
        }

        /** Bind host (default {@code 127.0.0.1}). */
        public Builder host(String host) {
            this.host = host;
            return this;
        }

        /** Bind port (required). */
        public Builder port(int port) {
            this.port = port;
            return this;
        }

        /**
         * Override the JSON-RPC endpoint URL published in the AgentCard.
         * Defaults to {@code http://<host>:<port>/a2a/jsonrpc/}.
         */
        public Builder endpoint(String endpoint) {
            this.endpoint = endpoint;
            return this;
        }

        /** Agent name in the card (defaults to {@code handler.getAgentName()}). */
        public Builder name(String name) {
            this.name = name;
            return this;
        }

        /** Agent description (defaults to {@code handler.getAgentDescription()}). */
        public Builder description(String description) {
            this.description = description;
            return this;
        }

        /** Card version (default {@code 1.0.0}). */
        public Builder version(String version) {
            this.version = version;
            return this;
        }

        /** Advertised skills in the AgentCard (default none). */
        public Builder skills(List<Skill> skills) {
            this.skills = skills == null ? List.of() : List.copyOf(skills);
            return this;
        }

        public OpenJiuwenA2aServer build() {
            if (port < 0) {
                throw new IllegalArgumentException("port is required (>=0)");
            }
            String resolvedName = resolveText(name, handler.getAgentName(), "agent");
            String resolvedDesc = resolveText(description, handler.getAgentDescription(), "");
            String resolvedEndpoint = (endpoint != null && !endpoint.isBlank())
                    ? endpoint
                    : defaultEndpoint(host, port);
            String cardJson = buildCardJson(resolvedName, resolvedDesc, version, resolvedEndpoint, skills);
            LOG.debug("OpenJiuwenA2aServer card json: {}", cardJson);
            JniA2aServer jni = new JniA2aServer(handler, cardJson, host, port);
            return new OpenJiuwenA2aServer(jni, resolvedEndpoint, resolvedName);
        }

        private static String resolveText(String primary, String secondary, String fallback) {
            if (primary != null && !primary.isBlank()) {
                return primary;
            }
            if (secondary != null && !secondary.isBlank()) {
                return secondary;
            }
            return fallback;
        }

        private static String defaultEndpoint(String host, int port) {
            return "http://" + host + ":" + port + A2aConstants.JSON_RPC_PATH + "/";
        }

        private static String buildCardJson(
                String name, String description, String version, String endpoint, List<Skill> skills) {
            Map<String, Object> card = new LinkedHashMap<>();
            card.put("name", name);
            card.put("description", description);
            card.put("version", version);
            card.put("endpoint", endpoint);
            List<Map<String, Object>> skillList = new ArrayList<>();
            for (Skill s : skills) {
                Map<String, Object> sk = new LinkedHashMap<>();
                sk.put("id", s.id());
                sk.put("name", s.name());
                sk.put("description", s.description());
                sk.put("tags", s.tags());
                skillList.add(sk);
            }
            card.put("skills", skillList);
            try {
                return MAPPER.writeValueAsString(card);
            } catch (Exception e) {
                throw new IllegalArgumentException("Failed to serialize agent card json", e);
            }
        }
    }

    /** A skill advertised in the AgentCard. */
    public record Skill(String id, String name, String description, List<String> tags) {
        public Skill {
            tags = tags == null ? List.of() : List.copyOf(tags);
        }
    }
}
