//! Global constants used across the agent-core framework.
//!
//! Mirrors Java `com.openjiuwen.core.common.constants.Constant`.
//! Utility class - no instantiation.

// ======================== IR Fields ========================

/// IR userFields key
pub const USER_FIELDS: &str = "userFields";

pub const QUERY: &str = "query";

/// IR systemFields key
pub const SYSTEM_FIELDS: &str = "systemFields";

// ======================== Workflow ========================

/// Workflow interaction marker
pub const INTERACTION: &str = "__interaction__";

/// Dynamic interaction input raised by nodes
pub const INTERACTIVE_INPUT: &str = "__interactive_input__";

pub const INPUTS_KEY: &str = "inputs";

pub const CONFIG_KEY: &str = "config";

pub const END_FRAME: &str = "all streaming outputs finish";

pub const END_NODE_STREAM: &str = "end node stream";

pub const LOOP_ID: &str = "__sys_loop_id";

pub const INDEX: &str = "index";

pub const FINISH_INDEX: &str = "finish_index";

// ======================== Safe Limit Constants ========================

/// Maximum collection size for safety
pub const MAX_COLLECTION_SIZE: u32 = 100_000;

/// Maximum expression length for safety
pub const MAX_EXPRESSION_LENGTH: u32 = 5_000;

/// Maximum AST depth for safety
pub const MAX_AST_DEPTH: u32 = 50;

/// Nested loop depth limit
pub const NESTED_LOOP_DEPTH: u32 = 1;
