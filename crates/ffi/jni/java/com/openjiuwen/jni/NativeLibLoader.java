package com.openjiuwen.jni;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.Locale;

/**
 * Loads the Rust native library ({@code libjiuwenrust_jni.so/.dylib/.dll})
 * that backs the {@code com.openjiuwen.jni.*} wrappers.
 *
 * <p>The native binary is packaged as a jar resource at
 * {@code native/<os>/<arch>/libjiuwenrust_jni.<ext>} (put there by the
 * openjiuwen-jni pom's resources step). At class-load time we extract it to a
 * per-content-hash directory under {@code ~/.hupii_agent/native/} and
 * {@link System#load(String)} the absolute path. This makes the agent-core-rust
 * jar self-contained: consumers (jiuwen_sa_java) no longer need
 * {@code -Djava.library.path} pointing at the Rust repo's {@code target/debug}.
 *
 * <p>The extract dir is keyed on the first 40 chars of the binary's SHA-1, so
 * upgrading the jar lands the new binary in a fresh subdir (no stale
 * overwrite, and concurrent JVMs using the old jar keep working). The dir is
 * process-writable; we don't try to clean old ones up.
 *
 * <p>Fallback: if the resource isn't on the classpath (e.g. a jar built without
 * the native-resources step, or running unit tests against a class tree that
 * has no binary bundled), we fall back to {@link System#loadLibrary(String)}
 * with {@code jiuwenrust_jni} — i.e. the classic {@code java.library.path}
 * lookup — so dev workflows that set the property still work.
 *
 * <p><b>Android:</b> the extraction path above cannot work there. {@code user.home}
 * is typically {@code /} (not writable), and since API 29 {@code System.load}
 * refuses a library that lives outside the APK's own {@code lib/<abi>/} directory
 * (W^X), so both steps of that path fail. On Android we therefore skip extraction
 * entirely and go straight to {@link System#loadLibrary(String)}, which resolves
 * the AAR's {@code jni/arm64-v8a/libjiuwenrust_jni.so} after AGP has packaged it
 * into {@code lib/arm64-v8a/}. Only the entry point below branches — the desktop
 * logic is byte-for-byte what it was.
 */
public final class NativeLibLoader {

    /** Library name (matches the Rust [lib] name in openjiuwen-jni/Cargo.toml). */
    static final String LIB_NAME = "jiuwenrust_jni";

    private static volatile boolean loaded = false;

    private NativeLibLoader() {}

    /**
     * Load the native library exactly once per JVM (idempotent). Safe to call
     * from every JNI wrapper's static block.
     */
    public static void load() {
        if (loaded) return;
        synchronized (NativeLibLoader.class) {
            if (loaded) return;
            doLoad();
            loaded = true;
        }
    }

    private static void doLoad() {
        // Android resolves the binary from the APK, never from a jar resource:
        // user.home there is typically "/" and API 29+ rejects System.load() on
        // anything outside the APK's own lib/<abi>/ (W^X). This also keeps us off
        // InputStream.readAllBytes() (API 33+) and saves the extract-and-copy.
        if (isAndroid()) {
            System.loadLibrary(LIB_NAME);
            return;
        }

        String osName = System.getProperty("os.name", "").toLowerCase(Locale.ROOT);
        String osArch = System.getProperty("os.arch", "");
        String osDir = classifyOs(osName);
        String archDir = classifyArch(osArch);
        String ext = extensionFor(osDir);
        // Resource path inside the jar: native/linux/x86_64/libjiuwenrust_jni.so
        // (lower-case os dir matches the os-maven-plugin ${os.detected.name}
        // output the pom uses to place the binary.)
        String resourcePath = "/native/" + osDir + "/" + archDir + "/" + libFileName(ext);

        try (InputStream in = NativeLibLoader.class.getResourceAsStream(resourcePath)) {
            if (in == null) {
                // No bundled binary → fall back to java.library.path lookup.
                // This keeps dev builds (no resources step) working.
                System.loadLibrary(LIB_NAME);
                return;
            }
            byte[] buf = readAll(in);
            String hash = sha1Hex(buf);
            Path dir = Paths.get(
                System.getProperty("user.home", "."),
                ".hupii_agent", "native", hash
            );
            Files.createDirectories(dir);
            Path libFile = dir.resolve(libFileName(ext));
            if (!Files.exists(libFile)) {
                Files.write(libFile, buf);
            }
            // set executable bit where the OS cares (no-op on Windows)
            try {
                libFile.toFile().setExecutable(true, true);
            } catch (SecurityException execError) {
                com.openjiuwen.core.common.logging.Loggers.COMMON.warning(
                        "setExecutable failed for " + libFile + ": " + execError.getMessage());
            }
            System.load(libFile.toAbsolutePath().toString());
        } catch (IOException | UnsatisfiedLinkError e) {
            // Last resort: fall back to loadLibrary so the error message is the
            // familiar "no jiuwenrust_jni in java.library.path" one if the
            // bundled load failed for some reason.
            System.loadLibrary(LIB_NAME);
        }
    }

    /**
     * True when running on Android's ART/Dalvik runtime — detected with no
     * compile-time dependency on {@code android.*}, so this class keeps compiling
     * (and keeps its desktop behaviour) on a plain JDK, which is also what makes
     * it testable off-device.
     *
     * <p>Three signals, cheapest first: the VM name is {@code "Dalvik"} on both
     * Dalvik and ART (ART kept the name for compatibility); the runtime name is
     * {@code "Android Runtime"}; and, as a last resort, the platform-only class
     * {@code android.os.Build} resolves on the boot classpath. Any one is decisive
     * — on a desktop JVM all three come up absent.
     */
    private static boolean isAndroid() {
        if (System.getProperty("java.vm.name", "").contains("Dalvik")) return true;
        if (System.getProperty("java.runtime.name", "").contains("Android")) return true;
        try {
            Class.forName("android.os.Build");
            return true;
        } catch (ClassNotFoundException | LinkageError e) {
            return false;
        }
    }

    /**
     * Drain an {@link InputStream} into a byte array — same contract as
     * {@link InputStream#readAllBytes()}, which is API 33 on Android and is covered
     * by neither D8's synthetic backports nor core library desugaring. Only the
     * API-1 {@code read(byte[], int, int)} primitive is used, so the desktop path
     * behaves exactly as before on every API level.
     */
    private static byte[] readAll(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] chunk = new byte[8192];
        int read;
        while ((read = in.read(chunk)) != -1) {
            out.write(chunk, 0, read);
        }
        return out.toByteArray();
    }

    /** Map os.name → the directory name used under native/. Lower-case to
     *  match the os-maven-plugin ${os.detected.name} output the pom uses. */
    private static String classifyOs(String osName) {
        if (osName.contains("linux")) return "linux";
        if (osName.contains("mac") || osName.contains("darwin")) return "osx";
        if (osName.contains("windows")) return "windows";
        // Unknown → use the raw lowercased string as a best-effort dir name.
        return osName.isEmpty() ? "unknown" : osName;
    }

    /** Map os.arch → the directory name used under native/. Matches the
     *  convention sqlite-jdbc / nar-maven use. */
    private static String classifyArch(String arch) {
        if (arch == null || arch.isEmpty()) return "unknown";
        String a = arch.toLowerCase(Locale.ROOT);
        if ("amd64".equals(a) || "x86_64".equals(a) || "x64".equals(a)) return "x86_64";
        if ("aarch64".equals(a) || "arm64".equals(a)) return "aarch_64";
        if ("arm".equals(a) || "aarch32".equals(a)) return "arm";
        if ("armv7".equals(a) || "armv7l".equals(a)) return "armv7";
        if ("ppc64".equals(a) || "ppc64le".equals(a)) return "ppc64";
        if ("riscv64".equals(a)) return "riscv64";
        if ("x86".equals(a) || "i386".equals(a) || "i486".equals(a) || "i586".equals(a) || "i686".equals(a)) return "x86";
        return arch;
    }

    private static String extensionFor(String osDir) {
        switch (osDir) {
            case "linux": return "so";
            case "osx": return "dylib";
            case "windows": return "dll";
            default: return "so";
        }
    }

    private static String libFileName(String ext) {
        return "lib" + LIB_NAME + "." + ext;
    }

    private static String sha1Hex(byte[] data) {
        try {
            MessageDigest md = MessageDigest.getInstance("SHA-1");
            byte[] digest = md.digest(data);
            StringBuilder sb = new StringBuilder(digest.length * 2);
            for (byte b : digest) sb.append(String.format("%02x", b));
            return sb.substring(0, Math.min(40, sb.length()));
        } catch (NoSuchAlgorithmException e) {
            // SHA-1 is mandatory in every JDK; if absent, fall back to length.
            return "len" + data.length;
        }
    }
}
