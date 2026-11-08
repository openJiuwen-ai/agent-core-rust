# 读取 Android 构建配置，并把校验后的值写入调用方 shell。
# 此文件由 build-android.sh 和 assemble-aar.sh 使用 source 引入，不启动子 shell，
# 因而 android_core_profile / android_cargo_profile / android_log_feature 可直接供调用脚本读取。
load_android_build_config() {
    # 第一个参数是 android-build.conf 的路径。
    android_config_path=$1

    # 配置文件缺失时立即失败，避免构建脚本悄悄使用错误的默认值。
    if [ ! -f "$android_config_path" ]; then
        echo "Android build config not found: $android_config_path" >&2
        return 2
    fi

    # 结果变量稍后保存配置值；seen 标记仅在值通过校验后设为 1，
    # 用于检查重复项，并在结尾确认必填项均已有效配置。
    # 解析出的 core_profile，例如 full。
    android_core_profile=
    # 解析出的 Cargo profile，例如 release 或 size。
    android_cargo_profile=
    # 解析出的 core 日志上限，例如 max_level_debug。
    android_log_feature=
    # 标记有效的 core_profile 是否已经解析过。
    android_seen_core_profile=
    # 标记有效的 cargo_profile 是否已经解析过。
    android_seen_cargo_profile=
    # 标记有效的 log_feature 是否已经解析过。
    android_seen_log_feature=

    # 逐行读取 key=value；同时处理末行没有换行符的配置文件。
    # 配置按字面匹配，不会自动去除等号两侧的空格。
    while IFS= read -r android_config_line || [ -n "$android_config_line" ]; do
        case "$android_config_line" in
            # 忽略空行和以 # 开头的注释行。
            ''|'#'*) continue ;;
            *=*)
                # 左侧作为键、右侧作为值，只在第一个等号处分割。
                android_config_key=${android_config_line%%=*}
                android_config_value=${android_config_line#*=}
                ;;
            *)
                # 非空、非注释行必须包含等号，否则配置格式无效。
                echo "Invalid Android build config line: $android_config_line" >&2
                return 2
                ;;
        esac

        case "$android_config_key" in
            core_profile)
                # 每个配置项只能出现一次，避免重复配置导致结果取决于行顺序。
                if [ -n "$android_seen_core_profile" ]; then
                    echo "Duplicate core_profile in $android_config_path" >&2
                    return 2
                fi
                # core_profile 只能选择 Rust core 的标准档位或 JNI 设备专用组合。
                case "$android_config_value" in
                    l0|l1|l2|cockipt_device|cockipt_device_no_mcp|full) android_core_profile=$android_config_value ;;
                    *)
                        echo "Invalid core_profile '$android_config_value' in $android_config_path" >&2
                        return 2
                        ;;
                esac
                android_seen_core_profile=1
                ;;
            cargo_profile)
                # Cargo profile 控制优化目标及产物目录，目前只开放 release 和 size。
                if [ -n "$android_seen_cargo_profile" ]; then
                    echo "Duplicate cargo_profile in $android_config_path" >&2
                    return 2
                fi
                case "$android_config_value" in
                    release|size) android_cargo_profile=$android_config_value ;;
                    *)
                        echo "Invalid cargo_profile '$android_config_value' in $android_config_path" >&2
                        return 2
                        ;;
                esac
                android_seen_cargo_profile=1
                ;;
            log_feature)
                # 日志上限与能力档位正交，每次只允许传入一个已知的 max_level_* feature。
                if [ -n "$android_seen_log_feature" ]; then
                    echo "Duplicate log_feature in $android_config_path" >&2
                    return 2
                fi
                case "$android_config_value" in
                    max_level_off|max_level_error|max_level_warn|max_level_info|max_level_debug|max_level_trace)
                        android_log_feature=$android_config_value
                        ;;
                    *)
                        echo "Invalid log_feature '$android_config_value' in $android_config_path" >&2
                        return 2
                        ;;
                esac
                android_seen_log_feature=1
                ;;
            *)
                # 仅接受明确声明的配置项；未知键通常表示配置项拼写错误。
                echo "Unknown Android build config key '$android_config_key' in $android_config_path" >&2
                return 2
                ;;
        esac
    done < "$android_config_path"

    # 三项都是构建必需配置；缺少任意一项都不继续打包。
    if [ -z "$android_seen_core_profile" ] || \
        [ -z "$android_seen_cargo_profile" ] || \
        [ -z "$android_seen_log_feature" ]; then
        echo "Android build config must define core_profile, cargo_profile, and log_feature" >&2
        return 2
    fi
}
