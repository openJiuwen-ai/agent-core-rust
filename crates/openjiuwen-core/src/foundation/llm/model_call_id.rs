use std::cell::RefCell;

/// Thread-scoped id for one chat-model invocation (mirrors java
/// `com.openjiuwen.core.foundation.llm.ModelCallIdContext`).
///
/// Lets framework `Before request chat model` logs share the same
/// `model_call_id` as `[LLM-INPUT]` / `[LLM-OUTPUT]`. The java original lives
/// in `openjiuwen_extension` so core stays clean; this rust mirror holds the
/// same thread-local state so the rust LLM path can read it without crossing
/// back into java.
thread_local! {
    static CURRENT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Set the current thread's `model_call_id`.
///
/// A `null` / blank id clears the slot (matches java `ModelCallIdContext.set`
/// which calls `CURRENT.remove()` on blank input). A non-blank id is trimmed
/// before storage.
pub fn set(model_call_id: &str) {
    let trimmed = model_call_id.trim();
    if trimmed.is_empty() {
        clear();
        return;
    }
    CURRENT.with(|c| *c.borrow_mut() = Some(trimmed.to_string()));
}

/// Get the current thread's `model_call_id`, or an empty string if unset
/// (matches java `ModelCallIdContext.get` which returns `""` for null).
pub fn get() -> String {
    CURRENT.with(|c| c.borrow().clone().unwrap_or_default())
}

/// Clear the current thread's `model_call_id` (matches java
/// `ModelCallIdContext.clear`).
pub fn clear() {
    CURRENT.with(|c| *c.borrow_mut() = None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_returns_empty_when_unset() {
        // Use a fresh thread so prior tests' state doesn't leak in.
        let h = std::thread::spawn(|| get());
        assert_eq!(h.join().unwrap(), "");
    }

    #[test]
    fn set_and_get_roundtrip() {
        let h = std::thread::spawn(|| {
            set("call-abc-123");
            let v = get();
            clear();
            v
        });
        assert_eq!(h.join().unwrap(), "call-abc-123");
    }

    #[test]
    fn set_trims_whitespace() {
        let h = std::thread::spawn(|| {
            set("  call-xyz  ");
            let v = get();
            clear();
            v
        });
        assert_eq!(h.join().unwrap(), "call-xyz");
    }

    #[test]
    fn set_blank_clears_slot() {
        let h = std::thread::spawn(|| {
            set("call-1");
            set("   ");
            get()
        });
        assert_eq!(h.join().unwrap(), "");
    }

    #[test]
    fn clear_empties_slot() {
        let h = std::thread::spawn(|| {
            set("call-2");
            clear();
            get()
        });
        assert_eq!(h.join().unwrap(), "");
    }

    #[test]
    fn state_is_thread_local() {
        // Setting on one thread must not leak to another.
        let h1 = std::thread::spawn(|| {
            set("call-isolated");
        });
        h1.join().unwrap();
        // This thread should still see empty (assuming no prior set here).
        let h2 = std::thread::spawn(|| get());
        assert_eq!(h2.join().unwrap(), "");
    }
}
