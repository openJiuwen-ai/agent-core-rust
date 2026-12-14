package com.openjiuwen.memory;

/**
 * Lite 宿主存储契约 v4。宿主提供三元组读写与用户枚举，写锁由引擎在进程内管理。
 * 回调同步执行，宿主应在工作线程调用引擎。回调失败时抛异常。
 */
public interface MemoryStorageAdapter {
    /**
     * 校验协议和表结构。请求示例
     * {@code {"contract_version":4,"allow_create_tables":false}}。
     * {@code allow_create_tables=false} 时只打开已有结构，成功可以返回 {@code null}。
     */
    String initialize(String requestJson) throws Exception;

    /**
     * 两种读取操作：
     * <ul>
     * <li>{@code memory_users_list}：请求 {@code {}}，返回 {@code {"user_ids":["u1"]}}。
     * 仅列出至少有一条三元组的用户，用户 ID 去重。</li>
     * <li>{@code memory_records_query}：请求 {@code {"user_id":"u1","subject":null}}，
     * 返回 {@code {"records":[{"subject":"我","relation":"氛围灯颜色","object":"蓝"}]}}。
     * {@code subject} 为 null 时读取该用户全部记录。</li>
     * </ul>
     */
    String read(String operation, String payloadJson) throws Exception;

    /**
     * 在一个事务中提交批次。{@code write_context.user_id} 指定用户；
     * {@code memory_records} 按主体和关系覆盖写入；{@code memory_record_deletes}
     * 按可选的 subject、relation 删除，两者均为 null 时删除该用户的全部记录。
     * {@code memory_records_rejected} 仅供审计。数组可缺省，成功可返回 null。
     * 宿主可在此改写或追加三元组，并负责这些改动的校验。后续查询返回最终值。
     */
    String commit(String batchJson) throws Exception;
}
