package com.openjiuwen.extensions.a2a.spec;

import java.util.HashMap;
import java.util.List;

/**
 * Security requirement, aligned with Rust {@code a2a::SecurityRequirement}
 * (type alias {@code HashMap<String, Vec<String>>}). Serialized flat as
 * {@code {"schemeName": ["scope1", "scope2"]}} (Rust native shape), NOT wrapped
 * in {@code {"schemes": {...}}} like the Java SDK. Extends {@link HashMap} so
 * Jackson serializes the entry map directly (flat wire).
 */
public class SecurityRequirement extends HashMap<String, List<String>> {
    private static final long serialVersionUID = 1L;
}
