package com.openjiuwen.memory;

/**
 * 宿主存储模式的选项。
 *
 * <p>{@code allowCreateTables}（默认 {@code false}）：控制
 * {@link MemoryStorageAdapter#initialize} 的行为——{@code false} 时适配器
 * 只能校验已有结构，不得建表；{@code true} 时适配器可按宿主自己的规则
 * 建表或迁移。两种取值下 AAR 都不生成任何 DDL。</p>
 *
 * <p>{@code fastPathJson}（可选）：K-V 规则快链路配置的 JSON 文本
 * （{@code fast_path} 段，含开关与词典资产）。lite 引擎（0.2.0）的
 * {@code write} 只走规则快链路——未配置词典时写入为 no-op；词典是核心
 * 配置资产，内容非法在引擎构造期 fail-fast。</p>
 */
public final class MemoryStorageOptions {

    /** 当前契约版本（与 native 侧 HOST_STORAGE_CONTRACT_VERSION 对齐）。 */
    public static final int CONTRACT_VERSION = 4;

    private final boolean allowCreateTables;
    private final String fastPathJson;

    private MemoryStorageOptions(boolean allowCreateTables, String fastPathJson) {
        this.allowCreateTables = allowCreateTables;
        this.fastPathJson = fastPathJson;
    }

    public static MemoryStorageOptions defaults() {
        return new MemoryStorageOptions(false, null);
    }

    public static Builder builder() {
        return new Builder();
    }

    public boolean allowCreateTables() {
        return allowCreateTables;
    }

    /** K-V 规则快链路配置 JSON 文本（null = 未配置）。 */
    public String fastPathJson() {
        return fastPathJson;
    }

    /** 序列化为 native 侧的 options JSON 形态。 */
    public String toJson() {
        StringBuilder json = new StringBuilder("{\"allow_create_tables\":").append(allowCreateTables);
        if (fastPathJson != null && !fastPathJson.isBlank()) {
            json.append(",\"fast_path\":").append(fastPathJson);
        }
        return json.append("}").toString();
    }

    /** 选项构造器。 */
    public static final class Builder {
        private boolean allowCreateTables = false;
        private String fastPathJson;

        private Builder() {}

        /** 是否允许适配器在初始化时创建自己的表（AAR 仍不建表）。 */
        public Builder allowCreateTables(boolean allow) {
            this.allowCreateTables = allow;
            return this;
        }

        /** K-V 规则快链路配置（fast_path 段 JSON 文本，null/空白 = 不启用）。 */
        public Builder fastPath(String fastPathJson) {
            this.fastPathJson = fastPathJson;
            return this;
        }

        public MemoryStorageOptions build() {
            return new MemoryStorageOptions(allowCreateTables, fastPathJson);
        }
    }
}
