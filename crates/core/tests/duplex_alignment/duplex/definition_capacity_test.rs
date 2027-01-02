use super::*;
#[tokio::test(start_paused = true)]
async fn rejected_definitions_never_consume_a_version_or_wake_the_queue() {
    let s = Scenario::new(r#"{"maxConcurrentModelCalls":1}"#).await;
    s.user("a").await;
    let other = s
        .agent
        .open_session(
            Scope {
                session_id: "2".into(),
                ..scope()
            },
            Attributes::new(),
        )
        .await
        .unwrap();
    other.submit(input("b"));
    pump().await;
    let mut changed_role = definition("{}");
    changed_role.role = "DA".into();
    let rejected = s.agent.reload_definition(changed_role);
    assert_eq!(rejected.status, "REJECTED");
    assert_eq!(rejected.version, 1);
    for json in [
        r#"{"maxConcurrentModelCalls":0}"#,
        r#"{"maxConcurrentToolCalls":-1}"#,
        r#"{"maxConcurrentToolCalls":1.1}"#,
        r#"{"modelMs":-1}"#,
        r#"{"capacityMs":-1}"#,
        r#"{"stepBudget":4294967297}"#,
        r#"{"maxIterations":"bad"}"#,
        r#"{"roundMs":-3}"#,
        r#"{"toolMs":-1}"#,
        r#"{"prepareMs":-2}"#,
        r#"{"afterMs":0}"#,
        r#"{"toolBackoffMs":-5}"#,
        r#"{"mergeWindowExtendMs":-4}"#,
        r#"{"mergeWaitMs":-4}"#,
        r#"{"concurrentPolicy":"false"}"#,
        r#"{"requiredMatchers":"bad"}"#,
        r#"{"stopOnError":[42]}"#,
        r#"{"stepBudget":2,"stepBudget":1}"#,
        "{} {}",
        r#"{"toolTimeouts":{"a":2,"a":3}}"#,
    ] {
        let r = s.agent.reload_definition(definition(json));
        assert_eq!(r.status, "FAILED", "{json}");
        assert_eq!(r.version, 1);
        assert!(SessionEngine::start(definition(json), s.ports.bindings()).is_err());
    }
    assert_eq!(s.count(), 1);
    assert_eq!(
        s.agent
            .reload_definition(definition(
                r#"{"maxConcurrentModelCalls":2,"b2WaitTimeoutMs":-1,"uaWaitMs":0}"#
            ))
            .version,
        2
    );
    pump().await;
    assert_eq!(s.count(), 2);
    assert_eq!(s.last().view.definition_version, 1);
}

#[tokio::test(start_paused = true)]
async fn remaining_budget_uses_whole_milliseconds_and_never_wraps() {
    for (remaining, expected) in [
        (Duration::from_nanos(1), Some(Duration::from_millis(1))),
        (Duration::from_micros(1950), Some(Duration::from_millis(1))),
        (Duration::MAX, None),
    ] {
        let s = Scenario::new("{}").await;
        let request = s.session.submit(Input {
            remaining,
            ..input("budget")
        });
        pump().await;
        assert_eq!(s.count(), 1);
        if let Some(limit) = expected {
            assert_eq!(s.last().remaining, limit);
        } else {
            assert!(s.last().remaining >= Duration::from_secs(1));
        }
        s.finish("answer", vec![]).await;
        assert_eq!(request.completed().await.status, "COMMITTED");
    }
}
