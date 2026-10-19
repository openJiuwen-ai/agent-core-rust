//! Whether `ReactLoop` writes messages into the shared session
//! `ModelContext`. Mirrors Java `ContextCommitPolicy`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextCommitPolicy {
    /// Formal react task: stamp and persist to the shared buffer.
    Loop,
    /// Matcher∥LLM warmup: model call only, no buffer writes.
    Speculative,
}

impl ContextCommitPolicy {
    /// Mirror Java `shouldPersist`.
    pub fn should_persist(&self) -> bool {
        matches!(self, Self::Loop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loop_persists() {
        assert!(ContextCommitPolicy::Loop.should_persist());
        assert!(!ContextCommitPolicy::Speculative.should_persist());
    }
}
