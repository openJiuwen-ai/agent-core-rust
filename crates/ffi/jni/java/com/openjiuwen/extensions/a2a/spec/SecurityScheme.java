package com.openjiuwen.extensions.a2a.spec;

import com.fasterxml.jackson.annotation.JsonInclude;
import com.fasterxml.jackson.annotation.JsonInclude.Include;
import com.fasterxml.jackson.annotation.JsonSubTypes;
import com.fasterxml.jackson.annotation.JsonTypeInfo;

/**
 * Security scheme, aligned with Rust {@code a2a::SecurityScheme} (5 variants).
 * Rust serializes each variant as a single-entry map
 * {@code {discriminator: inner}} with camelCase discriminator keys
 * ({@code apiKeySecurityScheme} / {@code httpAuthSecurityScheme} /
 * {@code oauth2SecurityScheme} / {@code openIdConnectSecurityScheme} /
 * {@code mtlsSecurityScheme}); Jackson's {@link JsonTypeInfo.As#WRAPPER_OBJECT}
 * mirrors this shape.
 *
 * <p>OAuth2 {@code flows} is typed as {@link Object} here - Rust has a
 * 5-variant {@code OAuthFlows} enum with 5 flow structs. Full enum alignment
 * is deferred to stage B (server wire contract test); client-side consumers
 * don't read security schemes.
 */
@JsonTypeInfo(use = JsonTypeInfo.Id.NAME, include = JsonTypeInfo.As.WRAPPER_OBJECT)
@JsonSubTypes(value = {
    @JsonSubTypes.Type(value = SecurityScheme.ApiKey.class, name = "apiKeySecurityScheme"),
    @JsonSubTypes.Type(value = SecurityScheme.HttpAuth.class, name = "httpAuthSecurityScheme"),
    @JsonSubTypes.Type(value = SecurityScheme.OAuth2.class, name = "oauth2SecurityScheme"),
    @JsonSubTypes.Type(value = SecurityScheme.OpenIdConnect.class, name = "openIdConnectSecurityScheme"),
    @JsonSubTypes.Type(value = SecurityScheme.MutualTls.class, name = "mtlsSecurityScheme"),
})
public sealed interface SecurityScheme
        permits SecurityScheme.ApiKey,
                SecurityScheme.HttpAuth,
                SecurityScheme.OAuth2,
                SecurityScheme.OpenIdConnect,
                SecurityScheme.MutualTls {

    String description();

    @JsonInclude(Include.NON_NULL)
    record ApiKey(String location, String name, String description) implements SecurityScheme {
    }

    @JsonInclude(Include.NON_NULL)
    record HttpAuth(String scheme, String description, String bearerFormat) implements SecurityScheme {
    }

    @JsonInclude(Include.NON_NULL)
    record OAuth2(Object flows, String description, String oauth2MetadataUrl) implements SecurityScheme {
    }

    @JsonInclude(Include.NON_NULL)
    record OpenIdConnect(String openIdConnectUrl, String description) implements SecurityScheme {
    }

    @JsonInclude(Include.NON_NULL)
    record MutualTls(String description) implements SecurityScheme {
    }
}
