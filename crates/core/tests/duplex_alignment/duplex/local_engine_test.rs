use super::*;
#[tokio::test(start_paused = true)]
async fn synchronous_tool_callback_cannot_reenter_model_before_returning() {
    struct Local(Arc<RecordingPorts>);
    #[async_trait]
    impl Tools for Local {
        async fn refresh(&self, _: &str, _: &str) -> PortResult<HashMap<String, Policy>> {
            Ok(HashMap::from([("local".into(), Policy::default())]))
        }
        fn execute(&self, _: Execution, b: BoundCall) -> Handle {
            b.report(fact(ReportKind::Completed, "local reply"));
            assert_eq!(self.0.requests.lock().unwrap().len(), 1);
            Handle::spawn(|_| async {})
        }
    }
    let s = Scenario::custom(definition("{}"), |p, b| {
        b.executors
            .insert("local".into(), Arc::new(Local(p.clone())));
    })
    .await;
    s.turn("user", vec![call("x")]).await;
    assert_eq!(s.bodies(), ["local reply"]);
}
