use super::architecture_guard::production_sources;
#[test]
fn decisions_do_not_invoke_ports_or_other_agents() {
    let sources = production_sources("duplex");
    assert!(sources.len() >= 30);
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
        if name == "async_react_loop.rs" {
            for forbidden in [
                "tokio::spawn",
                "reqwest::",
                "SystemTime::",
                ".generate(",
                ".execute(",
                ".submit(",
            ] {
                assert!(!body.contains(forbidden), "decision reached {forbidden}");
            }
            for suffix in body.split(".await").skip(1) {
                assert!(
                    suffix.starts_with(|c: char| c == '_' || c.is_alphanumeric()),
                    "decision reached .await"
                );
            }
        }
    }
}
