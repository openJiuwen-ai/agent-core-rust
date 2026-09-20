//! Prevent peer implementation dependencies from returning after the split.

use std::path::Path;

fn assert_no_imports(directory: &Path, forbidden: &[&str]) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            assert_no_imports(&path, forbidden);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            let source = std::fs::read_to_string(&path).unwrap();
            for import in forbidden {
                assert!(
                    !source.contains(import),
                    "{} depends on {}",
                    path.display(),
                    import
                );
            }
        }
    }
}

#[test]
fn peer_agents_depend_on_shared_contracts() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    assert_no_imports(&src.join("agent/single"), &["crate::duplexagent::"]);
    assert_no_imports(
        &src.join("duplexagent"),
        &["crate::agent::single::", "crate::single_agent::"],
    );
    assert_no_imports(
        &src.join("agent/api"),
        &[
            "crate::agent::single::",
            "crate::single_agent::",
            "crate::duplexagent::",
        ],
    );
}

#[test]
fn legacy_imports_are_the_same_public_types() {
    fn legacy_agent(
        agent: Box<dyn openjiuwen_core::agent::api::BaseAgent>,
    ) -> Box<dyn openjiuwen_core::single_agent::base::BaseAgent> {
        agent
    }
    fn legacy_api(
        agent: Box<dyn openjiuwen_core::agent_api::BaseAgent>,
    ) -> Box<dyn openjiuwen_core::agent::api::BaseAgent> {
        agent
    }
    let card: openjiuwen_core::single_agent::agent_card::AgentCard =
        openjiuwen_core::agent::api::AgentCard::new("compat", "compat", "same type");
    let agent: openjiuwen_core::agent::single::react_agent::ReActAgent =
        openjiuwen_core::single_agent::react_agent::ReActAgent::new(card);
    let agent = legacy_agent(legacy_api(Box::new(agent)));
    assert_eq!(agent.card().id(), "compat");

    let identity: openjiuwen_core::single_agent::runtime::RunIdentity =
        openjiuwen_core::agent::single::runtime::RunIdentity {
            session_id: "session".into(),
            run_id: "run".into(),
            agent_id: "compat".into(),
            parent_run_id: None,
        };
    assert_eq!(identity.agent_id, agent.card().id());
}
