/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2026-2026. All rights reserved.
 */

package com.openjiuwen.core.common.security;

import com.openjiuwen.core.common.exception.BaseError;
import com.openjiuwen.core.common.exception.ErrorHelper;
import com.openjiuwen.core.common.exception.StatusCode;

import javax.net.ssl.KeyManager;
import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLParameters;
import javax.net.ssl.TrustManager;
import javax.net.ssl.TrustManagerFactory;
import javax.net.ssl.X509TrustManager;
import java.io.InputStream;
import java.io.IOException;
import java.net.URI;
import java.net.http.HttpClient;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.GeneralSecurityException;
import java.security.KeyStore;
import java.security.SecureRandom;
import java.security.cert.Certificate;
import java.security.cert.CertificateFactory;
import java.security.cert.X509Certificate;
import java.util.List;
import java.util.Locale;

/**
 * SSL 工具：为 HTTPS 客户端准备 TLS 上下文与参数。
 *
 * <p>只接受 TLS 1.3 / 1.2 两个强协议，不使用会向下协商旧版本的 {@code "TLS"} 别名。
 * 证书模式要求显式指定 CA 文件，且该文件必须落在 {@code SAFE_CERT_DIR} 目录内。
 */
public final class SslUtils {

    /** 允许使用的协议，按优先级排列。 */
    private static final List<String> STRONG_PROTOCOLS = List.of("TLSv1.3", "TLSv1.2");

    /** 允许加载的证书文件大小上限（字节）。 */
    private static final long CERT_SIZE_LIMIT = 1024L * 1024L;

    /** 存放受信 CA 的目录环境变量名。 */
    private static final String SAFE_CERT_DIR_ENV = "SAFE_CERT_DIR";

    /** 分发证书所需的算法名。 */
    private static final String CERT_ALGORITHM = "X.509";

    /** 信任库中 CA 条目的别名。 */
    private static final String CA_ENTRY_ALIAS = "ca";

    private SslUtils() {
    }

    /**
     * 按文件系统路径加载 CA 并构造严格校验的 {@link SSLContext}。
     *
     * @param sslCertPath CA 证书路径（PEM）；为 null 时使用系统默认信任链
     * @return 已初始化的 SSLContext
     */
    public static SSLContext createStrictSslContext(String sslCertPath) {
        try {
            SSLContext context = newStrongContext();
            if (sslCertPath == null) {
                context.init(null, null, null);
                return context;
            }
            TrustManager[] chain = trustChainFor(loadCaCertificate(sslCertPath));
            context.init(null, chain, null);
            return context;
        } catch (BaseError domainFailure) {
            throw domainFailure;
        } catch (GeneralSecurityException | IOException | IllegalStateException failure) {
            throw sslFailure("failed to create SSL context: " + failure.getMessage(), failure);
        }
    }

    /**
     * 构造不做任何证书校验的 {@link SSLContext}。
     *
     * <p>仅供显式关闭校验的场景使用，对应 Python 侧 verify=false 的语义。
     *
     * @return 信任全部证书的 SSLContext
     */
    public static SSLContext createInsecureSslContext() {
        try {
            SSLContext context = newStrongContext();
            context.init(null, acceptAllManagers(), new SecureRandom());
            return context;
        } catch (GeneralSecurityException failure) {
            throw new IllegalStateException(
                    "build trust-all SSLContext failed: " + failure.getMessage(), failure);
        }
    }

    /**
     * 依据目标地址与校验开关配置 {@link HttpClient.Builder} 的 TLS 行为。
     *
     * <p>非 HTTPS 地址、或需要校验但未提供 CA 文件时不做任何改动。
     *
     * @param builder     待配置的客户端构造器
     * @param targetUrl   目标地址
     * @param verifySsl   是否校验对端证书链
     * @param sslCertPath 可选 CA 证书路径
     */
    public static void configureHttpClientSsl(HttpClient.Builder builder,
                                              String targetUrl,
                                              boolean verifySsl,
                                              String sslCertPath) {
        if (builder == null || targetUrl == null || targetUrl.isBlank()) {
            return;
        }
        URI target = URI.create(targetUrl);
        if (!"https".equalsIgnoreCase(target.getScheme())) {
            return;
        }
        if (!verifySsl) {
            applyInsecure(builder);
            return;
        }
        if (sslCertPath != null && !sslCertPath.isBlank()) {
            builder.sslContext(createStrictSslContext(sslCertPath));
            builder.sslParameters(strongParameters());
        }
    }

    /**
     * 读取环境变量或系统属性决定是否校验，并给出证书路径。
     *
     * @param verifySwitchEnv 校验开关的变量名
     * @param sslCertEnv      证书路径的变量名
     * @param triggerValues   关闭校验时开关的取值集合
     * @param urlIsHttps      目标地址是否为 HTTPS
     * @return 三元组 {@code [是否校验, 证书路径, 是否显式开启]}，元素类型为 Boolean/String/Boolean
     */
    public static Object[] getSslConfig(String verifySwitchEnv, String sslCertEnv,
                                        List<String> triggerValues, boolean urlIsHttps) {
        if (!urlIsHttps) {
            return disabledConfig();
        }
        String declared = readSetting(verifySwitchEnv);
        if (triggerValues.contains(declared.trim().toLowerCase(Locale.ROOT))) {
            return disabledConfig();
        }
        return declared.isBlank() ? defaultVerifyingConfig() : enforcingConfig(sslCertEnv);
    }

    /**
     * 批量关闭校验时的配置：不校验、无证书、非显式开启。
     *
     * @return 三元组
     */
    private static Object[] disabledConfig() {
        return new Object[]{Boolean.FALSE, null, Boolean.FALSE};
    }

    /**
     * 开关未设置时的配置：按系统默认信任链校验。
     *
     * @return 三元组
     */
    private static Object[] defaultVerifyingConfig() {
        return new Object[]{Boolean.TRUE, null, Boolean.FALSE};
    }

    /**
     * 开关被显式打开时的配置：要求提供显式证书。
     *
     * @param sslCertEnv 证书路径的变量名
     * @return 三元组
     */
    private static Object[] enforcingConfig(String sslCertEnv) {
        return new Object[]{Boolean.TRUE, readSetting(sslCertEnv), Boolean.TRUE};
    }

    /**
     * 把不安全模式写入客户端构造器。
     *
     * @param builder 目标构造器
     */
    private static void applyInsecure(HttpClient.Builder builder) {
        builder.sslContext(createInsecureSslContext());
        SSLParameters parameters = strongParameters();
        parameters.setEndpointIdentificationAlgorithm("");
        builder.sslParameters(parameters);
    }

    /**
     * 构造 SSLContext 实例，优先 TLS 1.3，不可用时回退 TLS 1.2。
     *
     * @return 未初始化的 SSLContext
     * @throws GeneralSecurityException 两个协议都不可用时抛出
     */
    private static SSLContext newStrongContext() throws GeneralSecurityException {
        for (String protocol : STRONG_PROTOCOLS) {
            try {
                return SSLContext.getInstance(protocol);
            } catch (GeneralSecurityException unsupported) {
                // 继续尝试下一个更宽松的强协议
            }
        }
        throw new GeneralSecurityException(
                "no supported TLS protocol among " + STRONG_PROTOCOLS);
    }

    /**
     * 生成只允许强协议的 SSL 参数。
     *
     * @return SSL 参数
     */
    private static SSLParameters strongParameters() {
        SSLParameters parameters = new SSLParameters();
        parameters.setProtocols(STRONG_PROTOCOLS.toArray(new String[0]));
        return parameters;
    }

    /**
     * 加载并校验 CA 证书文件。
     *
     * @param sslCertPath 证书路径
     * @return X.509 证书
     * @throws IOException              读取失败
     * @throws GeneralSecurityException 解析失败
     */
    private static X509Certificate loadCaCertificate(String sslCertPath)
            throws IOException, GeneralSecurityException {
        Path certificateFile = resolveWithinSafeDir(sslCertPath);
        ensureReasonableSize(certificateFile);
        CertificateFactory factory = CertificateFactory.getInstance(CERT_ALGORITHM);
        try (InputStream stream = Files.newInputStream(certificateFile)) {
            Certificate parsed = factory.generateCertificate(stream);
            if (!(parsed instanceof X509Certificate)) {
                throw new IllegalStateException("CA certificate must be X.509");
            }
            return (X509Certificate) parsed;
        }
    }

    /**
     * 解析证书路径并确认它位于受信目录内。
     *
     * @param sslCertPath 证书路径
     * @return 规范化后的证书路径
     * @throws IOException 路径无法规范化
     */
    private static Path resolveWithinSafeDir(String sslCertPath) throws IOException {
        String safeDir = System.getenv(SAFE_CERT_DIR_ENV);
        if (safeDir == null || safeDir.isBlank()) {
            throw sslFailure(SAFE_CERT_DIR_ENV + " is not set", null);
        }
        Path certificateFile = Path.of(sslCertPath).toRealPath();
        Path allowedRoot = Path.of(safeDir).toRealPath();
        if (!certificateFile.startsWith(allowedRoot)) {
            throw sslFailure("certificate path is outside the allowed directory", null);
        }
        return certificateFile;
    }

    /**
     * 确认证书文件非空且不超过上限。
     *
     * @param certificateFile 证书文件
     * @throws IOException 读取大小失败
     */
    private static void ensureReasonableSize(Path certificateFile) throws IOException {
        long bytes = Files.size(certificateFile);
        if (bytes == 0L || bytes > CERT_SIZE_LIMIT) {
            throw sslFailure("file size is invalid", null);
        }
    }

    /**
     * 用指定 CA 构造信任管理器数组。
     *
     * @param ca 受信 CA
     * @return 信任管理器数组
     * @throws GeneralSecurityException 信任库初始化失败
     * @throws IOException              信任库加载失败
     */
    private static TrustManager[] trustChainFor(X509Certificate ca)
            throws GeneralSecurityException, IOException {
        KeyStore store = KeyStore.getInstance(KeyStore.getDefaultType());
        store.load(null, null);
        store.setCertificateEntry(CA_ENTRY_ALIAS, ca);
        TrustManagerFactory factory = TrustManagerFactory.getInstance(
                TrustManagerFactory.getDefaultAlgorithm());
        factory.init(store);
        return factory.getTrustManagers();
    }

    /**
     * 构造接受全部证书的信任管理器数组。
     *
     * @return 单个 X509TrustManager 的数组
     */
    private static TrustManager[] acceptAllManagers() {
        return new TrustManager[]{new AcceptAllTrustManager()};
    }

    /**
     * 读取配置值：先查环境变量，再查系统属性。
     *
     * @param key 变量名
     * @return 非空取值
     * @throws IllegalStateException 两处都未设置时抛出
     */
    private static String readSetting(String key) {
        String fromEnv = System.getenv(key);
        if (fromEnv != null && !fromEnv.isBlank()) {
            return fromEnv;
        }
        String fromProperty = System.getProperty(key);
        if (fromProperty == null || fromProperty.isBlank()) {
            throw new IllegalStateException("readEnvOrProperty() returned no value");
        }
        return fromProperty;
    }

    /**
     * 构造 SSL 相关的领域错误。
     *
     * @param message 错误说明
     * @param cause   原始异常，可为 null
     * @return 领域错误
     */
    private static BaseError sslFailure(String message, Exception cause) {
        return ErrorHelper.buildError(StatusCode.COMMON_SSL_CONTEXT_INIT_FAILED,
                message, null, cause, null);
    }

    /**
     * 不做任何校验、接受全部证书的信任管理器。
     */
    private static final class AcceptAllTrustManager implements X509TrustManager {

        @Override
        public void checkClientTrusted(X509Certificate[] chain, String authType) {
            // 显式关闭校验时无需处理
        }

        @Override
        public void checkServerTrusted(X509Certificate[] chain, String authType) {
            // 显式关闭校验时无需处理
        }

        @Override
        public X509Certificate[] getAcceptedIssuers() {
            return new X509Certificate[0];
        }
    }
}
