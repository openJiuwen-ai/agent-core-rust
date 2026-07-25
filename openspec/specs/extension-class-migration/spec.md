# Spec: extension-class-migration

## Purpose

Govern the migration of Jiuwen-BBP's `openjiuwen_extension` module (165 extension classes) into the rust jar source tree at `crates/openjiuwen-jni/java/com/openjiuwen/{core,extensions}/`, ensuring the migrated set compiles against the existing mirrored core API and ships in the published `agent-core-rust` jar.

## Requirements

### Requirement: Extension classes SHALL be migrated into the rust jar source tree

The 165 extension classes currently in Jiuwen-BBP's `openjiuwen_extension` module SHALL be copied into `crates/openjiuwen-jni/java/com/openjiuwen/{core,extensions}/`, preserving their original package names. Classes already present in the rust jar (`AgentStreamEvent`, `AgentStreamEventType`, `RedisStore`, `RedisConnectionConfig`) SHALL be skipped to avoid duplicate same-package same-class definitions.

#### Scenario: Class lands under original package

- **WHEN** an extension class `com.openjiuwen.core.singleagent.delegation.CockpitDelegator` is migrated
- **THEN** the source file SHALL exist at `crates/openjiuwen-jni/java/com/openjiuwen/core/singleagent/delegation/CockpitDelegator.java` with `package com.openjiuwen.core.singleagent.delegation;` unchanged

#### Scenario: Already-present class is not duplicated

- **WHEN** `RedisStore` is encountered in the extension source set
- **THEN** no new `RedisStore.java` SHALL be written under `crates/openjiuwen-jni/java/` because it already exists there

#### Scenario: A2ARemoteClient carries latest working-tree content

- **WHEN** `extensions/a2a/client/A2ARemoteClient.java` (which has uncommitted changes in Jiuwen-BBP) is migrated
- **THEN** the migrated file SHALL match the current working-tree version in Jiuwen-BBP, not any specific committed revision

### Requirement: Migrated classes SHALL compile against the existing mirrored core API

Every migrated extension class SHALL compile without needing any class from `openjiuwen_src` that is not already mirrored in the rust jar. The extension → src compile gap SHALL be zero.

#### Scenario: No src class needs to be added to compile extensions

- **WHEN** all 161 net-new extension classes are placed and `./build.sh --clean --install` is run
- **THEN** compilation SHALL succeed without copying any additional class from `openjiuwen_src` into the rust jar

#### Scenario: Split-package coexistence is non-conflicting

- **WHEN** migrated `core.*` classes (same package as the 332 mirrored core classes) coexist in the same jar
- **THEN** there SHALL be no two files defining the same fully-qualified class name in the rust jar source tree

### Requirement: The built rust jar SHALL contain the full migrated class set

After migration, the published `agent-core-rust:0.1.12` jar SHALL contain the previously-mirrored 366 classes plus the net-new ~161 extension classes (≈531 total), verifiable via `jar tf`.

#### Scenario: Jar class count reflects migration

- **WHEN** `jar tf` lists the contents of the installed rust jar
- **THEN** the count of `com/openjiuwen/**/*.class` entries SHALL be approximately 531 (366 prior + ~161 migrated), and SHALL include representative classes from each migrated package (e.g. `core/singleagent/delegation/*`, `extensions/a2a/server/*`)
