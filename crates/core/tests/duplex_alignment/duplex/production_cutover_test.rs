use super::architecture_guard::production_sources;
#[test]
fn callbacks_have_no_unrestricted_access_to_the_session() {
    let files = production_sources("duplex/core");
    let mut generators = vec![];
    for (name, body) in files {
        if body.contains(".generate(") {
            generators.push(name.clone());
        }
        if name != "agent_runtime.rs" {
            assert!(!body.contains(".submit("), "{name} resubmits a request");
        }
        if name != "async_react_loop.rs" && name != "context_engine.rs" {
            assert!(!body.contains(".add_messages("), "history writer in {name}");
        }
    }
    generators.sort();
    assert_eq!(generators, ["effect_executor.rs", "round_generator.rs"]);
}
