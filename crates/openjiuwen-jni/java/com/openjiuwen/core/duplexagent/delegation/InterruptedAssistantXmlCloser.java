package com.openjiuwen.core.duplexagent.delegation;

import java.util.ArrayDeque;
import java.util.Deque;
import java.util.Locale;
import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * When barge cuts an assistant stream mid-tag, history should keep the partial text but
 * close any unfinished cockpit XML wrappers ({@code say} / {@code reason} / {@code tool_call})
 * so the next turn sees well-formed markup: {@code <say>\n…\n</say>}.
 */
public final class InterruptedAssistantXmlCloser {

    private static final Set<String> CLOSEABLE = Set.of("say", "reason", "tool_call");

    private static final Pattern TAG = Pattern.compile(
            "(?is)<\\s*(/?)\\s*([a-z_][\\w-]*)\\b[^>]*(/?)\\s*>");

    private InterruptedAssistantXmlCloser() {
    }

    /**
     * Appends {@code \n</tag>} for each unclosed closeable tag (LIFO). Already-closed markup
     * is left unchanged. Blank input returns as-is.
     */
    public static String closeOpenTags(String partial) {
        if (partial == null || partial.isEmpty()) {
            return partial == null ? "" : partial;
        }
        Deque<String> open = new ArrayDeque<>();
        Matcher matcher = TAG.matcher(partial);
        while (matcher.find()) {
            String slash = matcher.group(1);
            String name = matcher.group(2).toLowerCase(Locale.ROOT);
            String selfClose = matcher.group(3);
            if (!CLOSEABLE.contains(name)) {
                continue;
            }
            if (selfClose != null && !selfClose.isEmpty()) {
                continue;
            }
            if (slash != null && !slash.isEmpty()) {
                if (!open.isEmpty() && open.peek().equals(name)) {
                    open.pop();
                } else {
                    // Orphan close — ignore for stack purposes.
                    open.removeFirstOccurrence(name);
                }
            } else {
                open.push(name);
            }
        }
        if (open.isEmpty()) {
            return partial;
        }
        StringBuilder out = new StringBuilder(partial);
        while (!open.isEmpty()) {
            String tag = open.pop();
            String closer = "</" + tag + ">";
            if (endsWithIgnoreCase(out, closer)) {
                continue;
            }
            if (out.length() > 0 && out.charAt(out.length() - 1) != '\n') {
                out.append('\n');
            }
            out.append(closer);
        }
        return out.toString();
    }

    private static boolean endsWithIgnoreCase(CharSequence text, String suffix) {
        int n = text.length();
        int m = suffix.length();
        if (n < m) {
            return false;
        }
        return text.subSequence(n - m, n).toString().equalsIgnoreCase(suffix);
    }
}
