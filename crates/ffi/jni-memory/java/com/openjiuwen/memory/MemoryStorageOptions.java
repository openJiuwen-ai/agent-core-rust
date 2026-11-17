package com.openjiuwen.memory;

/**
 * 宿主存储模式的选项。
 *
 * <p>{@code allowCreateTables}（默认 {@code false}）：控制
 * {@link MemoryStorageAdapter#initialize} 的行为——{@code false} 时适配器
 * 只能校验已有结构，不得建表；{@code true} 时适配器可按宿主自己的规则
 * 建表或迁移。两种取值下 AAR 都不生成任何 DDL。</p>
 */
public final class MemoryStorageOptions {

    /** 当前契约版本（与 native 侧 HOST_STORAGE_CONTRACT_VERSION 对齐）。 */
    public static final int CONTRACT_VERSION = 1;

    private final boolean allowCreateTables;

    private MemoryStorageOptions(boolean allowCreateTables) {
        this.allowCreateTables = allowCreateTables;
    }

    public static MemoryStorageOptions defaults() {
        return new MemoryStorageOptions(false);
    }

    public static Builder builder() {
        return new Builder();
    }

    public boolean allowCreateTables() {
        return allowCreateTables;
    }

    /** 序列化为 native 侧的 options JSON 形态。 */
    public String toJson() {
        return "{\"allow_create_tables\":" + allowCreateTables + "}";
    }

    /** 选项构造器。 */
    public static final class Builder {
        private boolean allowCreateTables = false;

        private Builder() {}

        /** 是否允许适配器在初始化时创建自己的表（AAR 仍不建表）。 */
        public Builder allowCreateTables(boolean allow) {
            this.allowCreateTables = allow;
            return this;
        }

        public MemoryStorageOptions build() {
            return new MemoryStorageOptions(allowCreateTables);
        }
    }
}
