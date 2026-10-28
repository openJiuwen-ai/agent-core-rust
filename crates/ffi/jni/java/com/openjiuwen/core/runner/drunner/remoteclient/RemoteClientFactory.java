/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.runner.drunner.remoteclient;

import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Phase 3c skeleton for {@code RemoteClientFactory}.
 * <p>
 * Retains the provider registry semantics ({@link #register(String, RemoteClientProvider)}
 * and {@link #hasProvider(String)}) so extension modules can wire providers, and
 * exposes the {@link #createA2A(RemoteClientConfig)} entry point that delegates to a
 * registered {@code "A2A"} provider when present. The generic {@link #create(RemoteClientConfig)}
 * path is stubbed out (throws {@link UnsupportedOperationException}) because production
 * code paths targeted by Phase 3c go through {@code RemoteClientFactory.register} and the
 * A2A extension bootstrap, not through the generic create entrypoint. Full factory
 * behavior sinks to Rust in Phase 3d.
 *
 * @since 0.1.12
 * @see RemoteClientProvider
 * @see RemoteClient
 */
public final class RemoteClientFactory {

    private static final Map<String, RemoteClientProvider> REGISTRY = new ConcurrentHashMap<>();

    private RemoteClientFactory() {
    }

    /**
     * Register a remote client provider for a given protocol name.
     *
     * @param protocol the protocol name (e.g. "MQ", "A2A", "GRPC")
     * @param provider the provider that creates RemoteClient instances
     */
    public static void register(String protocol, RemoteClientProvider provider) {
        REGISTRY.put(protocol, provider);
    }

    /**
     * Create a remote client from a configuration.
     * <p>
     * Not exercised on production paths targeted by Phase 3c.
     *
     * @param config the remote client configuration
     * @return a new RemoteClient instance
     * @throws UnsupportedOperationException always, until Phase 3d lands the Rust sink
     */
    public static RemoteClient create(RemoteClientConfig config) {
        throw new UnsupportedOperationException("create not exercised on production paths");
    }

    /**
     * Create an A2A remote client.
     * <p>
     * Delegates to the provider registered under the {@code "A2A"} protocol when one is
     * present; otherwise throws {@link UnsupportedOperationException}.
     *
     * @param config the remote client configuration
     * @return a new A2A {@link RemoteClient} instance
     * @throws UnsupportedOperationException if no A2A provider is registered
     */
    public static RemoteClient createA2A(RemoteClientConfig config) {
        RemoteClientProvider provider = REGISTRY.get("A2A");
        if (provider == null) {
            throw new UnsupportedOperationException("No A2A remote client provider registered");
        }
        return provider.create(config);
    }

    /**
     * Check whether a provider is registered for the given protocol.
     *
     * @param protocol the protocol name
     * @return true if a provider exists
     */
    public static boolean hasProvider(String protocol) {
        return protocol != null && REGISTRY.containsKey(protocol);
    }
}
