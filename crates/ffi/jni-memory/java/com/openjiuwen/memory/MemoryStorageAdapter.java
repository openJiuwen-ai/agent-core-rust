package com.openjiuwen.memory;

/**
 * 宿主接管存储的语义契约（契约版本 1）。
 *
 * <p>实现方持有自己的 SQLite/Room 访问对象，把以下三个回调映射到
 * 自己定义的表；AAR 不接收数据库连接、不生成 SQL、不创建任何表
 * （{@code allowCreateTables=false} 时由实现方自行校验结构）。</p>
 *
 * <p><b>线程约定</b>：回调在引擎的 worker 线程上同步执行，请勿切到
 * UI 线程后再同步等待结果（会死锁）。批量 {@link #commit} 应在自己的
 * SQLite 事务中全量提交或回滚。</p>
 *
 * <p><b>失败约定</b>：抛出任意异常即表示该次操作失败；AAR 会将其转换
 * 为 {@code IllegalStateException}（消息含契约操作名，不含凭据）。</p>
 */
public interface MemoryStorageAdapter {

    /**
     * 初始化校验。载荷形如
     * {@code {"contract_version":1,"allow_create_tables":false}}。
     * {@code allow_create_tables=false} 时不得建表，只可校验已有结构。
     *
     * @param requestJson 初始化请求（JSON）
     * @return 应答 JSON（当前版本忽略内容，可返回 {@code null}）
     */
    String initialize(String requestJson) throws Exception;

    /**
     * 一次语义读取。operation 与载荷/应答形状见接入说明的契约表：
     * kv_get / kv_mget / kv_exists / kv_get_by_prefix / kv_exclusive_set /
     * message_get_by_id / message_query / message_count /
     * message_schema_version。
     *
     * @param operation   语义操作名
     * @param payloadJson 请求载荷（JSON 对象）
     * @return 应答 JSON（如 {@code {"value":"..."}} / {@code {"entries":[...]}}）
     */
    String read(String operation, String payloadJson) throws Exception;

    /**
     * 一次写入批次。批次 JSON 含（全部可缺省为空数组）：
     * {@code kv_upserts} / {@code kv_deletes} / {@code kv_delete_prefixes} /
     * {@code messages} / {@code message_updates} / {@code message_deletes} /
     * {@code message_delete_filters} / {@code schema_version}。
     * 实现方应在一个 SQLite 事务中执行整个批次。
     *
     * @param batchJson 写入批次（JSON 对象）
     * @return 应答 JSON（当前版本忽略内容，可返回 {@code null}）
     */
    String commit(String batchJson) throws Exception;
}
