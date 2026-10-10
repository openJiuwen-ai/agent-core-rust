/*
 * Copyright (c) Huawei Technologies Co., Ltd. 2025-2025. All rights reserved.
 */

#ifndef JIUWEN_LITE_BASE_DATABASE_H
#define JIUWEN_LITE_BASE_DATABASE_H

#include <string>
#include <unordered_map>
#include <variant>
#include <vector>
#include "AnyValue.h"

#if defined(__GNUC__) || defined(__clang__)
#define SET_VISIBLE __attribute__((visibility("default")))
#else
#define SET_VISIBLE
#endif

namespace jiuwen {

// 数据库类型枚举
enum class SET_VISIBLE DBType {
    RDB,  // 关系型数据库
    VDB,  // 向量数据库
    GDB  // 图数据库
};

// 数据库相关配置
struct SET_VISIBLE DBConfig {
    std::string dbProvider;  // mysql/postgresql/node4j
    DBType dbType;  // rdb/vdb/gdb
    // 关键参数，从optionalConf中单独提取
    std::string dbName;
    std::string databaseDir;
    // 各类数据库特有配置项
    std::unordered_map<std::string, jiuwen::AnyValue> optionalConf;
};

// 字段类型枚举（当前覆盖关系型和向量数据库的常见类型）
enum class SET_VISIBLE FieldType {
    INT64,
    DOUBLE,
    STRING,
    VECTOR_FLOAT  // 向量类型
};

// rdb的字段约束
struct SET_VISIBLE FieldConstraint {
    bool isPrimaryKey = false;
    bool isNullable = true;
};

// 通用数据类型（支持基础类型和向量）
using DBValue = std::variant<int64_t, double, std::string, std::vector<float>, size_t>;

// 建表各字段
struct SET_VISIBLE DBTableField {
    std::string name;  // 字段名
    FieldType type;  // 字段数据类型
    FieldConstraint constraint;  // 合并约束到字段中
    std::optional<DBValue> defaultValue;  // 默认值（可为空）
    std::string checkConstraints;  // 检查约束（可为空）
    size_t vectorDim = 1024;  // 向量维度（仅当type为VECTOR_FLOAT时有效）
};

// 建表数据结构
struct SET_VISIBLE DBTableSchema {
    std::string tableName;  // 表名
    std::vector<DBTableField> fields;  // 表内各字段细节
};

// 单条记录（字段名->值）
using DBRecord = std::unordered_map<std::string, DBValue>;

// 多条记录
using DBRecords = std::vector<DBRecord>;

// 查询条件（支持字段、操作符、值）
struct SET_VISIBLE DBCondition {
    std::string field;  // 字段名
    std::string op;  // 操作符（如"=", ">", "like", "in"等）
    DBValue value;  // 条件值
};

enum class SET_VISIBLE OrderDir { ASC = 0, DESC = 1 };

// 关系型查询参数（关系型数据库专用）
struct SET_VISIBLE RelationalQueryParams {
    std::string table;  // 表名
    std::vector<std::string> fields;  // 要查询的字段
    std::vector<DBCondition> where;  // WHERE条件
    std::unordered_map<std::string, OrderDir> orderBy;  // "field": OrderBy::ASC
    int limit = -1;  // 限制返回条数（-1表示无限制）
};

// 向量搜索参数（向量数据库专用）
struct SET_VISIBLE VectorQueryParams {
    std::string table;  // 表名
    std::string vectorField;  // 向量字段名
    std::vector<float> queryVector;  // 查询向量
    std::string metric = "cosine";  // 度量函数
    float simThreshold = 0.0f;  // 相似度阈值
    int top_k = 0;  // 返回前k条

    // 以下为需要关系型查询时的字段
    std::vector<std::string> fields;  // 要查询的字段
    std::vector<DBCondition> filterConditions;  // 执行关系型查询时
};

// 图搜索参数（图数据库专用），初步设计，目前无已实现的图数据库
struct SET_VISIBLE GraphQueryParams {
    std::vector<std::string> nodeLabels;  // 目标节点类型
    std::vector<std::string> relationshipTypes;  // 关系类型
    std::string pathConstraints;  // Cypher路径
    std::vector<DBCondition> nodeFilterConditions;  // 节点过滤条件
    std::vector<DBCondition> edgeFilterConditions;  // 边过滤条件
};
// 统一查询参数结构
struct SET_VISIBLE QueryParams {
    std::variant<RelationalQueryParams, VectorQueryParams, GraphQueryParams> params;
};

class SET_VISIBLE BaseDB {
public:
    BaseDB() = default;

    explicit BaseDB(const DBConfig& dbConfig){};

    virtual ~BaseDB() = default;

    virtual bool Init(const DBConfig& dbConfig) = 0;

    // 创建表结构
    virtual bool CreateTable(const jiuwen::DBTableSchema& tableSchema) = 0;

    // 新增记录
    virtual bool Add(const std::string& table, const DBRecords& records) = 0;

    // 更新记录（根据条件更新）
    virtual bool Update(const std::string& table, const std::vector<DBCondition>& conditions,
                        const DBRecord& updateData) = 0;

    // 删除记录（根据条件）
    virtual bool Delete(const std::string& table, const std::vector<DBCondition>& conditions) = 0;

    // 条件查询（返回匹配的记录）
    virtual DBRecords Query(const QueryParams& queryParams) = 0;
};

}  // namespace jiuwen
#endif  // JIUWEN_LITE_BASE_DATABASE_H
