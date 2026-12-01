/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.common.logging.defaults;

import com.openjiuwen.core.common.logging.LoggerProtocol;

import java.util.Collections;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.logging.Level;
import java.util.logging.Logger;

/**
 * LoggerProtocol implementation backed only by {@code java.util.logging}.
 *
 * <p>Deliberately minimal: no structured events, no filter chain, no SLF4J or
 * Logback dependency. Messages are handed to a JUL logger whose name is built
 * from {@link #NAME_PREFIX} and the logger kind, so hosts can intercept all
 * records by configuring that prefix once.
 *
 * <p>The {@code (String, Map)} constructor is referenced directly by
 * {@link com.openjiuwen.core.common.logging.LogManager}; no reflective lookup
 * is involved.
 */
public class DefaultLogger implements LoggerProtocol {

    /** Prefix for the underlying JUL logger name. */
    private static final String NAME_PREFIX = "openjiuwen.";

    /** Kind used when the caller passes no type name. */
    private static final String FALLBACK_NAME = "default";

    /** Level applied when configuration carries no {@code level} entry. */
    private static final Level FALLBACK_LEVEL = Level.INFO;

    /** Thresholds mapping numeric severities onto JUL levels. */
    private static final int THRESHOLD_SEVERE = 50;
    private static final int THRESHOLD_WARNING = 40;
    private static final int THRESHOLD_INFO = 20;

    /** Backing JUL logger. */
    private final Logger sink;

    /** Normalized logger kind; never blank. */
    private final String kind;

    /** Immutable configuration snapshot, replaced wholesale on reconfigure. */
    private volatile Map<String, Object> settings;

    /**
     * Creates a logger.
     *
     * @param logType logger kind; blank or null falls back to {@code default}
     * @param config  configuration entries; may be null
     */
    public DefaultLogger(String logType, Map<String, Object> config) {
        this.kind = normalizeKind(logType);
        this.sink = Logger.getLogger(NAME_PREFIX + this.kind);
        installSettings(config);
    }

    /**
     * Normalizes a logger kind, substituting a fallback for blank input.
     *
     * @param logType raw kind
     * @return non-blank kind
     */
    private static String normalizeKind(String logType) {
        if (logType == null || logType.trim().isEmpty()) {
            return FALLBACK_NAME;
        }
        return logType.trim();
    }

    /**
     * Produces an immutable copy of the supplied entries.
     *
     * @param source entries to copy; null yields an empty map
     * @return immutable copy
     */
    private static Map<String, Object> freeze(Map<String, Object> source) {
        if (source == null || source.isEmpty()) {
            return Collections.emptyMap();
        }
        return Collections.unmodifiableMap(new HashMap<>(source));
    }

    /**
     * Stores a new configuration snapshot and applies the level it implies.
     *
     * <p>Single place where {@link #settings} is assigned, so the field and the
     * backing logger never drift apart.
     *
     * @param config configuration entries; may be null
     */
    private void installSettings(Map<String, Object> config) {
        this.settings = freeze(config);
        this.sink.setLevel(configuredLevel());
    }

    /**
     * Resolves the JUL level implied by the current configuration.
     *
     * @return level named by the {@code level} entry, or the fallback
     */
    private Level configuredLevel() {
        Object declared = settings.get("level");
        if (declared == null) {
            return FALLBACK_LEVEL;
        }
        return levelFromText(String.valueOf(declared));
    }

    /**
     * Maps a textual level name onto a JUL level.
     *
     * @param name level name, case insensitive
     * @return matching level, or the fallback when unrecognized
     */
    private static Level levelFromText(String name) {
        return switch (name == null ? "" : name.toUpperCase(Locale.ROOT)) {
            case "DEBUG", "FINE" -> Level.FINE;
            case "WARNING", "WARN" -> Level.WARNING;
            case "ERROR", "SEVERE", "CRITICAL" -> Level.SEVERE;
            default -> FALLBACK_LEVEL;
        };
    }

    /**
     * Maps an SLF4J-style numeric severity onto a JUL level.
     *
     * @param severity numeric severity
     * @return matching level
     */
    private static Level levelFromNumber(int severity) {
        if (severity >= THRESHOLD_SEVERE) {
            return Level.SEVERE;
        }
        if (severity >= THRESHOLD_WARNING) {
            return Level.WARNING;
        }
        return severity >= THRESHOLD_INFO ? Level.INFO : Level.FINE;
    }

    /**
     * Substitutes {@code {}} placeholders with argument text, left to right.
     *
     * <p>Scanned character by character rather than through a regular
     * expression: on Android the ICU-backed matcher rejects a lone closing
     * brace, which previously made every argument-bearing call throw.
     *
     * <p>Surplus placeholders are preserved and surplus arguments ignored,
     * matching the conventional logging behavior.
     *
     * @param msg  message template
     * @param args substitution arguments
     * @return rendered message, empty when the template is null
     */
    private static String render(String msg, Object[] args) {
        if (msg == null) {
            return "";
        }
        if (args == null || args.length == 0) {
            return msg;
        }
        StringBuilder out = new StringBuilder(msg.length() + args.length * 8);
        int cursor = 0;
        int consumed = 0;
        while (consumed < args.length) {
            int slot = msg.indexOf("{}", cursor);
            if (slot < 0) {
                break;
            }
            out.append(msg, cursor, slot).append(args[consumed]);
            consumed++;
            cursor = slot + 2;
        }
        return out.append(msg, cursor, msg.length()).toString();
    }

    @Override
    public void log(int level, String msg, Object[] args) {
        // Render first so the log call itself carries no method invocation.
        String text = render(msg, args);
        sink.log(levelFromNumber(level), text);
    }

    @Override
    public void critical(String msg, Object[] args) {
        String text = "[CRITICAL] " + render(msg, args);
        sink.log(Level.SEVERE, text);
    }

    @Override
    public void exception(String msg, Throwable t, Object[] args) {
        sink.log(Level.SEVERE, render(msg, args), t);
    }

    @Override
    public void setLevel(int level) {
        sink.setLevel(levelFromNumber(level));
    }

    @Override
    public Logger logger() {
        return sink;
    }

    /**
     * Returns the configuration currently in force.
     *
     * <p>The snapshot is immutable, so it is handed out directly.
     *
     * @return immutable entries, never null
     */
    @Override
    public Map<String, Object> getConfig() {
        return settings;
    }

    /**
     * Replaces the configuration and applies it immediately.
     *
     * @param newConfig new entries; null clears the configuration
     */
    @Override
    public void reconfigure(Map<String, Object> newConfig) {
        installSettings(newConfig);
    }
}
