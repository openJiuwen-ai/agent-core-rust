#!/bin/sh
# 六档构建门禁。默认交叉编译并打包全部 AAR；--java-only 只验证 Java API 边界。
# 从仓库根目录或任意目录运行：sh crates/ffi/jni/scripts/android/profile-matrix.sh [--java-only]
# 环境要求与 assemble-aar.sh 相同；Java 模式只需要 JDK 21、Maven。
set -eu

here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
crate=$(CDPATH= cd -- "$here/../.." && pwd)
root=$(CDPATH= cd -- "$crate/../../.." && pwd)
java_only=
case "${1:-}" in
    --java-only) java_only=1 ;;
    '') ;;
    *) echo "usage: $0 [--java-only]" >&2; exit 2 ;;
esac

. "$here/build-config.sh"
load_android_build_config "${ANDROID_BUILD_CONFIG:-$here/android-build.conf}"
# 生成的临时配置只替换 core_profile，不改动开发者正在使用的配置文件。
mkdir -p "$root/temp"
work=$(mktemp -d "$root/temp/android-profile-matrix.XXXXXX")
trap 'rm -rf "$work"' EXIT

for profile in l0 l1 l2 cockipt_device cockipt_device_no_mcp full; do
    echo "=== Android API profile: $profile ==="
    if [ -n "$java_only" ]; then
        java "$here/JavaApiProfiles.java" prepare "$crate" "$profile"
        (cd "$crate" && mvn -Pandroid -Dmaven.test.skip=true \
            -Dandroid.core.profile="$profile" \
            -Djni.java.sources="target/android/$profile/sources" \
            -Dnative.target.dir="$crate/target/no-native-lib" compile)
        jar --create --file "$work/classes.jar" -C "$crate/target/android/$profile/classes" com
        java "$here/JavaApiProfiles.java" verify "$crate" "$profile" "$work/classes.jar"
    else
        if [ "$profile" = l1 ] || [ "$profile" = cockipt_device ] || [ "$profile" = cockipt_device_no_mcp ]; then
            # 验证 Cargo 实际解析的 core feature 闭包，防止 Java API 已裁剪而 native
            # 仍悄悄带入未选档位。标准 l1 与设备专用组合分别检查自己的契约。
            core_features=$(cd "$root" && cargo tree --locked -p openjiuwen-jni --target aarch64-linux-android \
                --no-default-features --features "$profile,$android_log_feature" \
                --depth 1 --prefix none --format '{p}|{f}' | sed -n 's/^openjiuwen-core .*|//p')
            [ -n "$core_features" ] || { echo "cannot resolve JNI core features" >&2; exit 1; }
            if [ "$profile" = l1 ]; then
                for feature in l0 l1; do
                    case ",$core_features," in
                        *",$feature,"*) ;;
                        *) echo "JNI l1 is missing core/$feature" >&2; exit 1 ;;
                    esac
                done
                for feature in models-dashscope models-inference-affinity tools-rest store-redis store-net a2a_client; do
                    case ",$core_features," in
                        *",$feature,"*) ;;
                        *) echo "JNI l1 is missing expected core/$feature" >&2; exit 1 ;;
                    esac
                done
            elif [ "$profile" = cockipt_device_no_mcp ]; then
                for feature in l0 models-custom store-sqlite memory-longterm multi_agent duplex_core; do
                    case ",$core_features," in
                        *",$feature,"*) ;;
                        *) echo "cockipt_device_no_mcp is missing core/$feature" >&2; exit 1 ;;
                    esac
                done
                for feature in l1 full models-dashscope models-inference-affinity tools-rest store-redis store-net memory-external a2a_client a2a_remote a2a_server duplex_agent workflow controller_agent skills tools-mcp; do
                    case ",$core_features," in
                        *",$feature,"*) echo "cockipt_device_no_mcp unexpectedly enables core/$feature" >&2; exit 1 ;;
                    esac
                done
            else
                for feature in l0 models-custom store-sqlite memory-longterm multi_agent duplex_local tools-mcp; do
                    case ",$core_features," in
                        *",$feature,"*) ;;
                        *) echo "cockipt_device is missing core/$feature" >&2; exit 1 ;;
                    esac
                done
                for feature in l1 full models-dashscope models-inference-affinity tools-rest store-redis store-net memory-external a2a_client a2a_remote a2a_server duplex_agent workflow controller_agent skills; do
                    case ",$core_features," in
                        *",$feature,"*) echo "cockipt_device unexpectedly enables core/$feature" >&2; exit 1 ;;
                    esac
                done
            fi
        fi
        printf 'core_profile=%s\ncargo_profile=%s\nlog_feature=%s\n' \
            "$profile" "$android_cargo_profile" "$android_log_feature" >"$work/build.conf"
        ANDROID_BUILD_CONFIG="$work/build.conf" sh "$here/assemble-aar.sh"
    fi
done
echo "Android profile matrix passed: l0, l1, l2, cockipt_device, cockipt_device_no_mcp, full"
