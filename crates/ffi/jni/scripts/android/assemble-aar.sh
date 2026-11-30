#!/bin/sh
# 按 android-build.conf 同时构建 Rust JNI 与 Java API，并输出独立档位的 AAR。
# 用法：crates/ffi/jni/scripts/android/assemble-aar.sh [--skip-native] [--skip-java]
# 环境：NDK r28+、Rust Android target、JDK 21、Maven、file/readelf/nm。
# ANDROID_BUILD_CONFIG 可指定其他配置文件；默认读取脚本同目录的 android-build.conf。
# --skip-* 仅复用产物，档位、类集合及调用方编译检查仍然执行。

set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
crate=$(CDPATH= cd -- "$here/../.." && pwd)
root=$(CDPATH= cd -- "$crate/../../.." && pwd)

. "$here/build-config.sh"
# 先把配置路径转成绝对路径，保证传给子脚本后不会因工作目录变化读到其他文件。
config=${ANDROID_BUILD_CONFIG:-$here/android-build.conf}
config=$(CDPATH= cd -- "$(dirname -- "$config")" && pwd)/$(basename -- "$config")
ANDROID_BUILD_CONFIG=$config
export ANDROID_BUILD_CONFIG
load_android_build_config "$config"

skip_native=
skip_java=
for arg in "$@"; do
    case "$arg" in
        --skip-native) skip_native=1 ;;
        --skip-java) skip_java=1 ;;
        -h|--help) sed -n '2,6p' "$0"; exit 0 ;;
        *) echo "assemble-aar.sh: unknown argument: $arg" >&2; exit 2 ;;
    esac
done

fail() {
    echo "assemble-aar.sh: $*" >&2
    exit 1
}

version=$(sed -n 's:.*<version>\([^<]*\)</version>.*:\1:p' "$crate/pom.xml" | head -1)
[ -n "$version" ] || fail "cannot read project version"
# 与 Cargo 一样，从 workspace 根目录解析相对的 CARGO_TARGET_DIR。
cd "$root"
target_dir=${CARGO_TARGET_DIR:-$root/target}
so=$target_dir/aarch64-linux-android/$android_cargo_profile/libjiuwenrust_jni.so
classes=$crate/target/android/$android_core_profile/classes
out=$crate/target/android-dist/$android_core_profile
work=$out/.stage
aar=$out/agent-core-rust-$version-$android_core_profile.aar
jni_zip=$out/agent-core-rust-android-$version-$android_core_profile-jniLibs.zip

if [ -z "$skip_native" ]; then
    echo "[1/4] building Android native library ($android_core_profile) ..."
    sh "$crate/build-android.sh"
fi
[ -f "$so" ] || fail "native library not found: $so"
# 校验配置与 so 内容；即便路径相同，也不能复用被其他档位覆盖过的库。
java "$here/JavaApiProfiles.java" check-native "$crate" "$android_core_profile" "$so" \
    "$android_cargo_profile,$android_log_feature"
sh "$here/assert-elf.sh" "$so"

if [ -z "$skip_java" ]; then
    echo "[2/4] compiling Java API ($android_core_profile, --release 17) ..."
    java "$here/JavaApiProfiles.java" prepare "$crate" "$android_core_profile"
    # 只编译生成目录，关闭全量测试源码的编译；各档 API 的外部正反向编译检查在 verify 中执行。
    # 资源复制指向不存在的目录，classes.jar 只取 com/，so 单独放在 AAR 的 jni/ 中。
    (cd "$crate" && mvn -Pandroid -Dmaven.test.skip=true \
        -Dandroid.core.profile="$android_core_profile" \
        -Djni.java.sources="target/android/$android_core_profile/sources" \
        -Dnative.target.dir="$crate/target/no-native-lib" compile)
fi
[ -d "$classes/com" ] || fail "no compiled classes in $classes (run without --skip-java)"

echo "[3/4] verifying and assembling $aar ..."
# 所有删除操作只作用于本档位固定的打包暂存目录；其他档位的产物可以同时保留。
mkdir -p "$out"
rm -rf "$work"
mkdir -p "$work/jni/arm64-v8a"
trap 'rm -rf "$work"' EXIT
(cd "$classes" && jar --create --file "$work/classes.jar" com)
java "$here/JavaApiProfiles.java" verify "$crate" "$android_core_profile" "$work/classes.jar"

cat >"$work/AndroidManifest.xml" <<'EOF'
<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android"
    package="com.openjiuwen.android">
    <uses-sdk android:minSdkVersion="26" />
</manifest>
EOF
cp "$so" "$work/jni/arm64-v8a/"
: >"$work/R.txt"
[ -f "$here/proguard.txt" ] || fail "missing consumer ProGuard rules"
cp "$here/proguard.txt" "$work/proguard.txt"
# 配置随包交付，接收方无需依赖文件名来判断档位；此文件不新增运行时 API。
printf 'core_profile=%s\ncargo_profile=%s\nlog_feature=%s\n' \
    "$android_core_profile" "$android_cargo_profile" "$android_log_feature" >"$work/build-info.properties"
# JDK jar 生成标准 ZIP 容器，无需额外安装 zip；AAR 根目录不添加 JAR manifest。
(cd "$work" && jar --create --no-manifest --file "$work/artifact.aar" \
    AndroidManifest.xml classes.jar R.txt jni proguard.txt build-info.properties)
mkdir -p "$work/libs/arm64-v8a"
cp "$so" "$work/libs/arm64-v8a/"
(cd "$work/libs" && jar --create --no-manifest --file "$work/jniLibs.zip" arm64-v8a)
# 校验全部通过后再替换最终文件，避免失败时覆盖上一次可用的 AAR。
mv "$work/artifact.aar" "$aar"
mv "$work/jniLibs.zip" "$jni_zip"

echo "[4/4] copying the integration guide ..."
cp "$crate/Android-接入说明.md" "$out/"
echo "done: $aar ($(wc -c <"$aar") bytes)"
echo "      $jni_zip ($(wc -c <"$jni_zip") bytes)"
jar --list --file "$aar"
