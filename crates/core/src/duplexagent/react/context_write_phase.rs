//! Phase hint for `ReactLoop` context-write extensions. Mirrors Java
//! `ContextWritePhase`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextWritePhase {
    /// Initial system / user messages during `prepareModelContext`.
    Initial,
    /// Assistant message after each model call in the ReAct loop.
    Assistant,
    /// Tool result messages after tool execution.
    ToolResults,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variants_distinct() {
        assert_ne!(ContextWritePhase::Initial, ContextWritePhase::Assistant);
        assert_ne!(ContextWritePhase::Assistant, ContextWritePhase::ToolResults);
    }
}
