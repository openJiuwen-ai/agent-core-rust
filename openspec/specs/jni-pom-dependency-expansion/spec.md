# Spec: jni-pom-dependency-expansion

## Purpose

Govern the set of Maven dependencies declared in `crates/openjiuwen-jni/pom.xml` so that the migrated extension classes can resolve the third-party artifacts they depend on, and so that those dependency versions align with Jiuwen-BBP ahead of the stage-2 dependency switch.

## Requirements

### Requirement: jni pom SHALL declare a2a/mcp/jedis/protobuf dependencies

The `crates/openjiuwen-jni/pom.xml` SHALL add the dependencies required by the migrated extension classes: `a2a-java-sdk-client`, `a2a-java-sdk-client-transport-jsonrpc`, `a2a-java-sdk-server-common`, `a2a-java-sdk-transport-jsonrpc`, `protobuf-java`, `jedis`, and the MCP set (`mcp-bom` imported, `mcp-core`, `mcp-json-jackson2`).

#### Scenario: A2A classes find their SDK on the classpath

- **WHEN** the 36 migrated `extensions.a2a.*` classes compile
- **THEN** `a2a-java-sdk-client`, `a2a-java-sdk-server-common`, and the two transport artifacts SHALL be declared in `crates/openjiuwen-jni/pom.xml` and resolve successfully

#### Scenario: Redis-backed classes find jedis

- **WHEN** `RedisA2aTaskStore` and any redis-using migrated class compiles
- **THEN** `jedis` SHALL be declared as a dependency in the jni pom

#### Scenario: MCP-task classes find the MCP SDK

- **WHEN** the 26 migrated `core.foundation.tool.mcp.tasks` classes compile
- **THEN** `mcp-bom` (import scope), `mcp-core`, and `mcp-json-jackson2` SHALL be declared in the jni pom

### Requirement: Dependency versions SHALL align with Jiuwen-BBP

All newly added dependency versions in the jni pom SHALL match the versions used in Jiuwen-BBP's `openjiuwen_extension/pom.xml` and the demo root pom, so that the eventual stage-2 dependency switch produces no transitive conflicts.

#### Scenario: Version alignment verified before a2a batch

- **WHEN** the third migration batch (a2a classes) begins
- **THEN** the a2a-sdk, mcp, jedis, and protobuf versions in `openjiuwen_extension/pom.xml` and the Jiuwen-BBP demo root pom SHALL have been compared, and the jni pom SHALL use the aligned version

#### Scenario: No transitive conflict at build

- **WHEN** `./build.sh --clean --install` runs the maven leg after the pom is expanded
- **THEN** the build SHALL not fail due to dependency mediation conflicts among a2a-sdk / mcp transitive artifacts

> **2026-09-07 修订注**：`a2a-native-rust-drop-sdk`（已归档）曾以 REMOVED delta 要求移除
> a2a-java-sdk/protobuf 依赖；后按「rust 全 native + Java 薄壳保留」路线**范围修订**——server
> 薄壳仍需 spec 类型，依赖保留。本条主 spec 保留早期「添加依赖」阶段的语义，不再有移除要求。
