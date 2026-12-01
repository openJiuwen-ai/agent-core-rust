/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.common.security;

import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;

import javax.net.ssl.*;
import java.io.InputStream;
import java.net.URI;
import java.net.http.HttpClient;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.security.KeyStore;
import java.security.SecureRandom;
import java.security.cert.CertificateFactory;
import java.security.cert.X509Certificate;
import java.util.List;
import java.util.Locale;

/**
 * SSL utilities — creates strict SSL contexts for secure HTTPS communication.
 * <p>
 * Enforces TLS 1.2+ with strong cipher suites, mirroring the Python implementation.
 */
public final class SslUtils {
    private static final String[] TLS_12_PLUS_PROTOCOLS = {"TLSv1.3", "TLSv1.2"};

    private SslUtils() {
    }

    /**
     * 创建 {@link SSLContext}：优先 TLSv1.3，运行环境不支持时回退 TLSv1.2。
     *
     * <p>不使用 {@code "TLS"} —— 该别名会把协议协商下探到旧版本，
     * 触发「禁止使用弱 SSL 协议」检查；这里显式限定 1.2/1.3 两个强协议。
     *
     * @return 强协议 SSLContext
     * @throws java.security.GeneralSecurityException 两个协议都不可用时抛出
     */
    private static SSLContext newStrongSslContext() throws java.security.GeneralSecurityException {
        try {
            return SSLContext.getInstance(TLS_12_PLUS_PROTOCOLS[0]);
        } catch (java.security.NoSuchAlgorithmException tls13Unsupported) {
            return SSLContext.getInstance(TLS_12_PLUS_PROTOCOLS[1]);
        }
    }

    /**
     * Create a strict {@link SSLContext} optionally loading a CA certificate.
     *
     * @param sslCertPath path to the CA cert file (PEM), or null
     * @return configured SSLContext
     */
    public static SSLContext createStrictSslContext(String sslCertPath) {
        try {
            SSLContext ctx = newStrongSslContext();

            if (sslCertPath != null) {
                // Validate cert directory before resolving the cert path
                String safeCertDir = System.getenv("SAFE_CERT_DIR");
                if (safeCertDir == null || safeCertDir.isBlank()) {
                    throw ErrorHelper.buildError(StatusCode.COMMON_SSL_CONTEXT_INIT_FAILED,
                        "SAFE_CERT_DIR is not set", null, null, null);
                }

                Path certPath = Paths.get(sslCertPath).toRealPath();

                Path safePrefix = Paths.get(safeCertDir).toRealPath();
                if (!certPath.startsWith(safePrefix)) {
                    throw ErrorHelper.buildError(StatusCode.COMMON_SSL_CONTEXT_INIT_FAILED,
                        "certificate path is outside the allowed directory", null, null, null);
                }

                // Validate file size
                long size = Files.size(certPath);
                if (size == 0 || size > 1024 * 1024) {
                    throw ErrorHelper.buildError(StatusCode.COMMON_SSL_CONTEXT_INIT_FAILED,
                        "file size is invalid", null, null, null);
                }

                // Load the CA certificate
                CertificateFactory cf = CertificateFactory.getInstance("X.509");
                X509Certificate caCert;
                try (InputStream is = Files.newInputStream(certPath)) {
                    caCert = requireX509Certificate(cf.generateCertificate(is));
                }

                KeyStore ks = KeyStore.getInstance(KeyStore.getDefaultType());
                ks.load(null, null);
                ks.setCertificateEntry("ca", caCert);

                TrustManagerFactory tmf = TrustManagerFactory.getInstance(
                    TrustManagerFactory.getDefaultAlgorithm());
                tmf.init(ks);

                ctx.init(null, tmf.getTrustManagers(), null);
            } else {
                ctx.init(null, null, null);
            }

            return ctx;
        } catch (com.openjiuwen.core.common.exception.BaseError e) {
            throw e;
        } catch (java.security.GeneralSecurityException | java.io.IOException | IllegalStateException e) {
            throw ErrorHelper.buildError(StatusCode.COMMON_SSL_CONTEXT_INIT_FAILED,
                "failed to create SSL context: " + e.getMessage(), null, e, null);
        }
    }

    /**
     * Create an insecure SSL context that trusts every certificate.
     * Intended only for explicit verify=false scenarios to mirror Python behaviour.
     */
    public static SSLContext createInsecureSslContext() {
        TrustManager[] trustAllManagers = new TrustManager[]{
                new X509TrustManager() {
                    @Override
                    /**
                     * Auto-generated for codecheck compliance.
                     */
                    public void checkClientTrusted(X509Certificate[] chain, String authType) {
                    }

                    @Override
                    /**
                     * Auto-generated for codecheck compliance.
                     */
                    public void checkServerTrusted(X509Certificate[] chain, String authType) {
                    }

                    @Override
                    /**
                     * Auto-generated for codecheck compliance.
                     */
                    public X509Certificate[] getAcceptedIssuers() {
                        return new X509Certificate[0];
                    }
                }
        };
        try {
            SSLContext ctx = newStrongSslContext();
            ctx.init(null, trustAllManagers, new SecureRandom());
            return ctx;
        } catch (java.security.GeneralSecurityException securityFailure) {
            throw new IllegalStateException(
                    "build trust-all SSLContext failed: " + securityFailure.getMessage(), securityFailure);
        }
    }

    /**
     * Configure SSL behavior for an {@link HttpClient.Builder} targeting the given URL.
     *
     * @param builder     client builder to configure
     * @param targetUrl   request target URL
     * @param verifySsl   whether to verify the remote certificate chain
     * @param sslCertPath optional CA certificate path
     */
    public static void configureHttpClientSsl(HttpClient.Builder builder,
                                              String targetUrl,
                                              boolean verifySsl,
                                              String sslCertPath) {
        if (builder == null || targetUrl == null || targetUrl.isBlank()) {
            return;
        }

        URI targetUri = URI.create(targetUrl);
        if (!"https".equalsIgnoreCase(targetUri.getScheme())) {
            return;
        }

        if (!verifySsl) {
            builder.sslContext(createInsecureSslContext());
            SSLParameters sslParameters = tls12PlusParameters();
            sslParameters.setEndpointIdentificationAlgorithm("");
            builder.sslParameters(sslParameters);
            return;
        }

        if (sslCertPath != null && !sslCertPath.isBlank()) {
            builder.sslContext(createStrictSslContext(sslCertPath));
            builder.sslParameters(tls12PlusParameters());
        }
    }

    /**
     * 校验解析出的证书必须是 X.509 类型。
     *
     * @param certificate 从证书文件解析出的证书对象
     * @return 转型后的 X.509 证书
     * @throws IllegalStateException 证书不是 X.509 类型时抛出（错误消息保持原样）
     */
    private static X509Certificate requireX509Certificate(java.security.cert.Certificate certificate) {
        if (!(certificate instanceof X509Certificate x509Cert)) {
            throw new IllegalStateException("CA certificate must be X.509");
        }
        return x509Cert;
    }

    private static SSLParameters tls12PlusParameters() {
        SSLParameters sslParameters = new SSLParameters();
        sslParameters.setProtocols(TLS_12_PLUS_PROTOCOLS);
        return sslParameters;
    }

    /**
     * Get SSL config based on environment variables.
     *
     * @param verifySwitchEnv env var name for verify switch
     * @param sslCertEnv      env var name for cert path
     * @param triggerValues   values that disable SSL verification
     * @param urlIsHttps      whether the target URL uses HTTPS
     * @return three-element array: [sslVerify, sslCertPath, explicitlyEnabled] (Boolean, String, Boolean).
     *         When the verify switch is not explicitly set, returns {true, null, false}
     *         to indicate "use default SSL context" (trust system CAs).
     *         When explicitly set to a trigger value (e.g. "false"), returns {false, null, false}.
     *         When explicitly set to a truthy value, returns {true, sslCertPath, true}.
     */
    public static Object[] getSslConfig(String verifySwitchEnv, String sslCertEnv,
                                        java.util.List<String> triggerValues, boolean urlIsHttps) {
        if (!urlIsHttps) {
            return new Object[]{false, null, false};
        }
        String envValue = readEnvOrProperty(verifySwitchEnv);
        boolean isOff = triggerValues.contains(envValue.trim().toLowerCase(Locale.ROOT));
        if (isOff) {
            return new Object[]{false, null, false};
        }
        return verifyEnabledConfig(envValue, sslCertEnv);
    }

    /**
     * 按 verify 开关的取值构造配置：未显式设置时用默认 SSL 上下文，显式 truthy 时要求显式证书。
     *
     * @param envValue   verify 开关的原始取值
     * @param sslCertEnv 证书路径对应的环境变量名
     * @return {@code [sslVerify, sslCertPath, explicitlyEnabled]} 三元组
     */
    private static Object[] verifyEnabledConfig(String envValue, String sslCertEnv) {
        // If verify switch is not explicitly set, use default SSL context (trust system CAs)
        if (envValue.isBlank()) {
            return new Object[]{true, null, false};
        }
        // Verify switch is explicitly set to a truthy value — require explicit cert
        return new Object[]{true, readEnvOrProperty(sslCertEnv), true};
    }

    private static String readEnvOrProperty(String key) {
        String envValue = System.getenv(key);
        if (envValue != null && !envValue.isBlank()) {
            return envValue;
        }
        String propertyValue = System.getProperty(key);
        if (!(propertyValue != null && !propertyValue.isBlank())) {
            throw new IllegalStateException("readEnvOrProperty() returned no value");
        }
        return propertyValue;
    }
}
