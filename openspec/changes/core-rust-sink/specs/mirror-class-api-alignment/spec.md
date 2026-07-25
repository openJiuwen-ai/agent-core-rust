## MODIFIED Requirements

### Requirement: Mirrored core classes SHALL match the openjiuwen_src contract, including when thinned to native

When a migrated extension class references a mirrored core class whose signature has drifted from `openjiuwen_src` (the API contract source), the mirrored class in `crates/openjiuwen-jni/java/` SHALL be corrected to align with the src contract. `openjiuwen_src` SHALL NOT be modified. Under `core-rust-sink`, mirrored core classes transition from pure-java implementations to java thin interfaces (public API retained, method bodies delegating to native); the public API SHALL continue to match the src contract throughout and after this transition.

#### Scenario: tool_calls signature drift is fixed in the mirror

- **WHEN** a migrated extension class references `JniModelContext.getContextWindow` and the `tool_calls` field is dropped relative to the src contract
- **THEN** the mirrored class in `crates/openjiuwen-jni/java/` SHALL be corrected so `tool_calls` is preserved, matching the src contract, and `openjiuwen_src` SHALL remain unchanged

#### Scenario: src is never edited to fix mirror drift

- **WHEN** any mirror-class API drift is discovered during migration or sinking
- **THEN** the fix SHALL be applied only under `crates/openjiuwen-jni/java/` (or the Rust side that feeds the mirror), and the `openjiuwen_src` tree SHALL have zero file modifications attributable to this change

#### Scenario: thinning to native preserves public API contract

- **WHEN** a mirrored core class is sunk to rust native (method bodies become `private native`)
- **THEN** the class's public method signatures and fields SHALL remain unchanged and SHALL still match the `openjiuwen_src` contract, so `openjiuwen_demo` and `openjiuwen_extension` consumers compile and behave identically

### Requirement: Alignment direction SHALL be mirror-to-src, not src-to-mirror

When a signature mismatch is found between a mirrored class and the corresponding `openjiuwen_src` class, the mirrored class SHALL be changed to match the src signature, and the src class SHALL NOT be modified. This fixes the alignment direction as mirror-to-src so `openjiuwen_src` remains the authoritative API reference the rust jar mirrors. This direction is unchanged by `core-rust-sink` thinning: the java thin interface (and the rust implementation behind it) SHALL conform to src, never the reverse.

#### Scenario: Drift resolved toward src

- **WHEN** a signature mismatch is found between a mirrored class and the corresponding `openjiuwen_src` class
- **THEN** the mirrored class SHALL be changed to match the src signature, and the src class SHALL NOT be changed to match the mirror

#### Scenario: Thinning does not reverse alignment direction

- **WHEN** a mirrored class is thinned to native and a rust-side behavior differs from the java implementation
- **THEN** the rust implementation SHALL be adjusted to conform to the src-backed public API behavior, and `openjiuwen_src` SHALL NOT be edited to accommodate the rust implementation
