/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.common.logging;

import com.openjiuwen.core.common.logging.defaults.DefaultLogger;

import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Supplier;

/**
 * Registry and factory hub for named loggers.
 *
 * <p>Callers ask for a logger by name; the manager resolves the configuration
 * for that name, builds the logger through the active factory and caches the
 * result so subsequent lookups are lock free.
 *
 * <p>All mutable state is held in a single instance ({@link #HOLDER}) rather
 * than in loose statics, which keeps reset semantics and visibility easy to
 * reason about.
 */
public final class LogManager {

    /** Configuration lookup used when no provider has been installed. */
    private static final Map<String, Map<String, Object>> NO_OVERRIDES = Collections.emptyMap();

    /** Baseline settings applied to loggers created without explicit entries. */
    private static final Map<String, Object> BASELINE_SETTINGS =
            Map.of("level", "INFO", "output", "console");

    /** Process wide state holder. */
    private static final State HOLDER = new State();

    private LogManager() {
    }

    /**
     * Supplies a logger instance for a name plus its configuration entries.
     */
    @FunctionalInterface
    public interface LoggerFactory {

        /**
         * Builds one logger.
         *
         * @param logType logger name
         * @param config  configuration entries for that name
         * @return ready to use logger
         */
        LoggerProtocol create(String logType, Map<String, Object> config);
    }

    /**
     * Mutable state kept out of the class statics.
     */
    private static final class State {

        /** Cache of already built loggers, keyed by name. */
        private final Map<String, LoggerProtocol> cache = new ConcurrentHashMap<>();

        /** Factory used for loggers the caller did not supply. */
        private volatile LoggerFactory factory;

        /** Whether the eager pass over configured names has run. */
        private volatile boolean primed;

        /**
         * Returns the effective factory, installing the built-in one on first use.
         *
         * @return factory in use
         */
        LoggerFactory effectiveFactory() {
            LoggerFactory current = factory;
            if (current != null) {
                return current;
            }
            synchronized (this) {
                if (factory == null) {
                    factory = DefaultLogger::new;
                }
                return factory;
            }
        }

        /**
         * Builds and caches every logger declared by the configuration provider.
         */
        void prime() {
            synchronized (this) {
                if (primed) {
                    return;
                }
                LoggerFactory active = effectiveFactory();
                configuredNames().forEach((name, entries) ->
                        cache.computeIfAbsent(name, key -> active.create(key, entries)));
                primed = true;
            }
        }

        /**
         * Clears all cached loggers and returns to the unprimed state.
         */
        void clear() {
            synchronized (this) {
                cache.clear();
                primed = false;
                factory = null;
            }
        }
    }

    /**
     * Installs the factory used for loggers created from now on.
     *
     * @param factory factory to install; null restores the built-in one
     */
    public static void setDefaultLoggerFactory(LoggerFactory factory) {
        HOLDER.factory = factory;
    }

    /**
     * Builds the loggers declared by the configuration provider.
     *
     * <p>Safe to call repeatedly; the work happens once until {@link #reset()}.
     */
    public static void initialize() {
        HOLDER.prime();
    }

    /**
     * Registers a caller supplied logger, replacing any cached logger of that name.
     *
     * @param logType logger name
     * @param logger  logger instance
     */
    public static void registerLogger(String logType, LoggerProtocol logger) {
        HOLDER.cache.put(logType, logger);
    }

    /**
     * Returns the logger for a name, building and caching it when absent.
     *
     * @param logType logger name
     * @return logger for that name
     */
    public static LoggerProtocol getLogger(String logType) {
        HOLDER.prime();
        return HOLDER.cache.computeIfAbsent(logType,
                name -> HOLDER.effectiveFactory().create(name, settingsFor(name)));
    }

    /**
     * Returns a snapshot of every cached logger.
     *
     * @return immutable view of the cache
     */
    public static Map<String, LoggerProtocol> getAllLoggers() {
        HOLDER.prime();
        return Map.copyOf(HOLDER.cache);
    }

    /**
     * Drops all cached loggers and the installed factory; intended for tests.
     */
    public static void reset() {
        HOLDER.clear();
    }

    /**
     * Resolves the configuration entries for one logger name.
     *
     * @param logType logger name
     * @return configured entries, or the baseline settings when none are declared
     */
    private static Map<String, Object> settingsFor(String logType) {
        Map<String, Object> declared = configuredNames().get(logType);
        return declared != null ? declared : BASELINE_SETTINGS;
    }

    /**
     * Asks the installed provider for its per-name configuration.
     *
     * @return provider output, or an empty map when no provider is installed
     */
    private static Map<String, Map<String, Object>> configuredNames() {
        Supplier<Map<String, Map<String, Object>>> source = LogConfigProvider.source();
        if (source == null) {
            return NO_OVERRIDES;
        }
        Map<String, Map<String, Object>> supplied = source.get();
        return supplied != null ? supplied : NO_OVERRIDES;
    }

    /**
     * Holder for the pluggable configuration source.
     */
    public static final class LogConfigProvider {

        /** Installed provider, if any. */
        private static volatile Supplier<Map<String, Map<String, Object>>> installed;

        private LogConfigProvider() {
        }

        /**
         * Installs the configuration source.
         *
         * @param provider supplier of per-name configuration; null clears it
         */
        public static void setProvider(Supplier<Map<String, Map<String, Object>>> provider) {
            installed = provider;
        }

        /**
         * Returns the installed configuration source.
         *
         * @return installed supplier, possibly null
         */
        static Supplier<Map<String, Map<String, Object>>> source() {
            return installed;
        }

        /**
         * Returns the configuration currently declared for all names.
         *
         * @return declared entries, empty when nothing is installed
         */
        static Map<String, Map<String, Object>> getLogConfig() {
            Map<String, Map<String, Object>> resolved = configuredNames();
            if (resolved.isEmpty()) {
                return new LinkedHashMap<>();
            }
            return resolved;
        }
    }
}
