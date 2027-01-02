use super::architecture_guard::production_sources;
#[test]
fn decisions_do_not_invoke_ports_or_other_agents() {
    let sources = production_sources("duplex");
    assert!(sources.len() >= 32);
    let decisions = [
        "async_react_loop.rs",
        "round_transitions.rs",
        "tool_transitions.rs",
    ];
    for file in decisions {
        assert!(
            sources.iter().any(|(name, _)| name == file),
            "missing {file}"
        );
    }
    for (name, body) in sources {
        for forbidden in [
            "crate::runner",
            "crate::react_agent",
            "crate::controller_agent",
            "crate::multi_agent",
            "crate::a2a",
            "crate::duplexagent::react::",
        ] {
            assert!(!body.contains(forbidden), "{name} references {forbidden}");
        }
        for (call, owner) in [
            (".prepare_archive(", "archive_context_engine.rs"),
            (".publish_prepared(", "context_engine.rs"),
            (".add_messages(", "async_react_loop.rs"),
        ] {
            if body.contains(call) {
                assert_eq!(name, owner, "{name} reached {call}");
            }
        }
        if body.contains(".get_context_window(") {
            assert!(
                matches!(name.as_str(), "context_engine.rs" | "context.rs"),
                "{name} read a window directly"
            );
        }
        if decisions.contains(&name.as_str()) {
            for forbidden in [
                "tokio::spawn",
                "reqwest::",
                "SystemTime::",
                ".generate(",
                ".execute(",
                ".submit(",
            ] {
                assert!(!body.contains(forbidden), "{name} reached {forbidden}");
            }
            for suffix in body.split(".await").skip(1) {
                assert!(
                    suffix.starts_with(|c: char| c == '_' || c.is_alphanumeric()),
                    "{name} reached .await"
                );
            }
        }
    }
}
