package com.openjiuwen.jni;

import org.junit.jupiter.api.Test;

import java.util.UUID;

import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertThrows;

/**
 * {@link JniEmbeddingProvider} 注册契约：空白参数、空回调与重复 id。
 */
class JniEmbeddingProviderTest {

    private static final JniEmbeddingProvider.HostEmbeddingCall STUB =
            requestJson -> "{\"embeddings\":[[0.1,0.2]]}";

    private static String uniqueProviderId(String prefix) {
        return prefix + "-" + UUID.randomUUID();
    }

    @Test
    void register_accepts_new_provider_id() {
        assertDoesNotThrow(
                () -> JniEmbeddingProvider.register(uniqueProviderId("jni-embedding-test"), 2, STUB));
    }

    @Test
    void register_rejects_duplicate_provider_id() {
        String providerId = uniqueProviderId("jni-embedding-dup");
        JniEmbeddingProvider.register(providerId, 2, STUB);
        assertThrows(IllegalStateException.class,
                () -> JniEmbeddingProvider.register(providerId, 2, STUB));
    }

    @Test
    void register_rejects_blank_provider_id() {
        assertThrows(IllegalStateException.class,
                () -> JniEmbeddingProvider.register("   ", 2, STUB));
    }

    @Test
    void register_rejects_non_positive_dimension() {
        assertThrows(IllegalStateException.class,
                () -> JniEmbeddingProvider.register(uniqueProviderId("jni-embedding-dim"), 0, STUB));
    }

    @Test
    void register_rejects_null_callback() {
        assertThrows(IllegalStateException.class,
                () -> JniEmbeddingProvider.register(uniqueProviderId("jni-embedding-null"), 2, null));
    }
}
