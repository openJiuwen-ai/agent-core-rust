use super::*;
struct Fixed(Match, u64);
#[async_trait]
impl Matcher for Fixed {
    async fn match_input(&self, _: RoundInput) -> PortResult<Match> {
        if self.1 > 0 {
            tokio::time::sleep(Duration::from_millis(self.1)).await;
        }
        Ok(self.0.clone())
    }
}
fn hit(s: &str) -> Match {
    Match::Hit {
        answer: answer(s, vec![]),
        covered_ids: Default::default(),
    }
}

async fn voice_race(delay_ms: u64) -> Scenario {
    let mut d = definition(r#"{"matcherMs":200,"raceMs":30}"#);
    d.race = vec!["rejector_llm".into()];
    Scenario::custom(d, |_, bindings| {
        let reject = Match::Hit {
            answer: Answer {
                text: "<silent/>".into(),
                silent: true,
                ..Default::default()
            },
            covered_ids: ["noise".to_owned()].into(),
        };
        bindings
            .matchers
            .insert("rejector_llm".into(), Arc::new(Fixed(reject, delay_ms)));
    })
    .await
}

#[tokio::test(start_paused = true)]
async fn voice_race_releases_the_fc_answer_once_at_the_formal_deadline() {
    let s = voice_race(100).await;
    s.user("noise").await;
    s.finish("FC", vec![]).await;
    advance(29).await;
    assert!(s.said.lock().unwrap().is_empty());
    advance(1).await;
    assert_eq!(s.history(), "UA");
    assert_eq!(*s.said.lock().unwrap(), ["FC"]);
    advance(100).await;
    assert_eq!(s.history(), "UA");
    assert_eq!(*s.said.lock().unwrap(), ["FC"]);
}

#[tokio::test(start_paused = true)]
async fn silent_race_hit_commits_history_and_discards_a_buffered_plan_or_error() {
    for failed in [true, false] {
        let s = voice_race(20).await;
        s.user("noise").await;
        if failed {
            s.sink().fail("unavailable", false);
        } else {
            s.finish("", vec![call("must_not_run")]).await;
        }
        advance(10).await;
        assert!(s.history().is_empty());
        advance(10).await;
        assert_eq!(s.history(), "UA");
        assert!(s.said.lock().unwrap().is_empty());
        assert!(s.calls.lock().unwrap().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn pre_uses_one_shared_window_and_skips_model_on_hit() {
    let mut d = definition("{}");
    d.pre = vec!["first".into(), "second".into()];
    let s = Scenario::custom(d, |_, b| {
        b.matchers
            .insert("first".into(), Arc::new(Fixed(Match::Miss, 0)));
        b.matchers
            .insert("second".into(), Arc::new(Fixed(hit("match"), 0)));
    })
    .await;
    let r = s.user("question").await;
    assert_eq!(r.completed().await.status, "COMMITTED");
    assert_eq!(*s.windows.lock().unwrap(), [WindowUse::Matcher]);
    assert_eq!(s.count(), 0);
    assert_eq!(*s.said.lock().unwrap(), ["match"]);
}
#[tokio::test(start_paused = true)]
async fn race_preserves_priority_and_never_runs_buffered_tool_plan() {
    let mut d = definition("{}");
    d.race = vec!["high".into(), "low".into()];
    let s = Scenario::custom(d, |_, b| {
        b.matchers
            .insert("high".into(), Arc::new(Fixed(hit("first"), 50)));
        b.matchers
            .insert("low".into(), Arc::new(Fixed(hit("second"), 0)));
    })
    .await;
    s.user("u").await;
    s.chunk(1, "buffered", false).await;
    s.end(2, "buffered", vec![call("stale")]).await;
    assert!(s.said.lock().unwrap().is_empty());
    advance(51).await;
    assert_eq!(*s.said.lock().unwrap(), ["first"]);
    assert!(s.calls.lock().unwrap().is_empty());
}
#[tokio::test(start_paused = true)]
async fn replays_buffered_deltas_once_and_truncates_gaps_after_selection() {
    let mut d = definition(r#"{"raceMs":10}"#);
    d.race = vec!["slow".into()];
    let s = Scenario::custom(d, |_, b| {
        b.matchers
            .insert("slow".into(), Arc::new(Fixed(Match::Miss, 100)));
    })
    .await;
    s.user("u").await;
    s.chunk(1, "a", false).await;
    s.chunk(1, "a", false).await;
    s.end(2, "abc", vec![]).await;
    advance(11).await;
    assert_eq!(*s.said.lock().unwrap(), ["a", "bc"]);
    let direct = Scenario::new("{}").await;
    direct.user("u").await;
    direct.chunk(1, "p", false).await;
    direct.chunk(3, "q", false).await;
    assert!(direct.writes.lock().unwrap()[0].segment[1].incomplete);
}
#[tokio::test(start_paused = true)]
async fn required_denial_never_executes_a_tool_bearing_safety_answer() {
    let mut d = definition(r#"{"requiredMatchers":["guard"]}"#);
    d.pre = vec!["guard".into()];
    let s = Scenario::custom(d, |_, b| {
        b.matchers.insert(
            "guard".into(),
            Arc::new(Fixed(Match::Deny(Some(answer("bad", vec![call("x")]))), 0)),
        );
    })
    .await;
    assert_eq!(s.user("u").await.completed().await.status, "REJECTED");
    assert!(s.history().is_empty());
    assert_eq!(s.count(), 0);
}

async fn racing(config: &str, high: Fixed, low: Fixed) -> Scenario {
    let mut def = definition(config);
    def.race = vec!["high".into(), "low".into()];
    Scenario::custom(def, |_, b| {
        b.matchers.insert("high".into(), Arc::new(high));
        b.matchers.insert("low".into(), Arc::new(low));
    })
    .await
}

#[tokio::test(start_paused = true)]
async fn race_timer_starts_at_model_completion_and_respects_user_deadline() {
    let s = racing("{}", Fixed(Match::Miss, 20_000), Fixed(Match::Miss, 20_000)).await;
    s.user("old").await;
    advance(3100).await;
    s.finish("model", vec![]).await;
    advance(2999).await;
    assert!(s.said.lock().unwrap().is_empty());
    advance(1).await;
    assert_eq!(*s.said.lock().unwrap(), ["model"]);
    for complete in [false, true] {
        let s = racing("{}", Fixed(Match::Miss, 20_000), Fixed(Match::Miss, 20_000)).await;
        s.user("old").await;
        s.chunk(1, "buffered", false).await;
        let old = s.sink();
        if complete {
            s.end(2, "buffered", vec![call("ghost")]).await;
        }
        s.user("new").await;
        advance(3000).await;
        assert_eq!(s.last().view.origin_id, "new");
        assert!(s.last().view.history.is_empty());
        assert_eq!(
            old.accept(frame(2, "late", vec![call("late")])).status,
            "CLOSED"
        );
        assert!(s.said.lock().unwrap().is_empty());
        assert!(s.calls.lock().unwrap().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn candidate_timeout_releases_all_frames_and_the_model_stays_open() {
    for n in [0, 2] {
        let s = racing(
            r#"{"matcherMs":2000,"raceMs":3000}"#,
            Fixed(hit("late"), 2500),
            Fixed(Match::Miss, 0),
        )
        .await;
        s.user("ask").await;
        for i in 1..=n {
            s.chunk(i, "x", false).await;
        }
        advance(1999).await;
        assert!(s.said.lock().unwrap().is_empty());
        advance(1).await;
        assert_eq!(s.said.lock().unwrap().len(), n as usize);
        advance(500).await;
        let expected = format!("{}y", "x".repeat(n as usize));
        s.end(n + 1, &expected, vec![]).await;
        assert_eq!(s.said.lock().unwrap().concat(), expected);
        assert_eq!(s.history(), "UA");
    }
}

#[tokio::test(start_paused = true)]
async fn malformed_frames_cannot_displace_the_winning_match_or_reveal_the_prefix() {
    for seq in [1, 3] {
        let s = racing("{}", Fixed(hit("safe"), 50), Fixed(hit("second"), 0)).await;
        let r = s.user("u").await;
        let sink = s.sink();
        s.chunk(1, "buffered", true).await;
        s.chunk(seq, "conflict", false).await;
        assert_eq!(
            sink.accept(frame(2, "late", vec![call("stale")])).status,
            "CLOSED"
        );
        advance(50).await;
        assert_eq!(r.completed().await.status, "COMMITTED");
        advance(4000).await;
        assert_eq!(*s.said.lock().unwrap(), ["safe"]);
        assert_eq!(s.count(), 1);
        assert_eq!(s.history(), "UA");
        assert!(s.calls.lock().unwrap().is_empty());
        assert_eq!(s.cancels.lock().unwrap().len(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn retry_waits_for_every_matcher_then_uses_the_original_backoff() {
    let s = racing("{}", Fixed(Match::Miss, 500), Fixed(Match::Miss, 200)).await;
    s.user("u").await;
    s.chunk(2, "invalid", true).await;
    advance(500).await;
    assert_eq!(s.count(), 1);
    assert!(s.said.lock().unwrap().is_empty());
    assert!(s.history().is_empty());
    advance(99).await;
    assert_eq!(s.count(), 1);
    advance(1).await;
    assert_eq!(s.count(), 2);
    s.finish("retry", vec![]).await;
    advance(500).await;
    assert_eq!(*s.said.lock().unwrap(), ["retry"]);
    assert_eq!(s.history(), "UA");
}

#[tokio::test(start_paused = true)]
async fn a_broken_model_keeps_the_original_candidate_deadline_and_physical_lease() {
    let s = racing(
        r#"{"matcherMs":150,"raceMs":1000,"modelRetries":0,"maxConcurrentModelCalls":1}"#,
        Fixed(Match::Miss, 1000),
        Fixed(hit("low"), 0),
    )
    .await;
    s.user("old").await;
    advance(90).await;
    s.chunk(2, "gap", false).await;
    advance(59).await;
    assert!(s.history().is_empty());
    advance(1).await;
    assert_eq!(*s.said.lock().unwrap(), ["low"]);
    s.user("next").await;
    assert_eq!(s.count(), 1);
    s.stop(0, "STOPPED");
    pump().await;
    assert_eq!(s.count(), 2);
    assert_eq!(s.last().view.origin_id, "next");
}

#[tokio::test(start_paused = true)]
async fn invalid_stream_does_not_reset_a_short_race_timeout() {
    let s = racing(
        r#"{"matcherMs":2000,"raceMs":100,"modelRetries":0}"#,
        Fixed(hit("late"), 200),
        Fixed(Match::Miss, 150),
    )
    .await;
    s.user("u").await;
    s.chunk(1, "private", false).await;
    s.chunk(1, "conflict", true).await;
    advance(99).await;
    assert!(s.said.lock().unwrap().is_empty());
    advance(1).await;
    assert_eq!(*s.said.lock().unwrap(), ["failed"]);
    advance(200).await;
    assert_eq!(s.history(), "UA");
    assert_eq!(s.count(), 1);
}

struct BatchMatcher {
    covered: usize,
    deny: bool,
}
#[async_trait]
impl Matcher for BatchMatcher {
    async fn match_input(&self, input: RoundInput) -> PortResult<Match> {
        if input.view.source == "U" {
            return Ok(Match::Miss);
        }
        if self.deny {
            return Ok(Match::Deny(None));
        }
        Ok(Match::Hit {
            answer: answer("batch", vec![]),
            covered_ids: input
                .input
                .iter()
                .take(self.covered)
                .map(|m| m.id.clone())
                .collect(),
        })
    }
}

#[tokio::test(start_paused = true)]
async fn incomplete_batch_match_cannot_suppress_individual_members() {
    for covered in [1, 2] {
        let mut def = definition("{}");
        def.pre.push("partial".into());
        let s = Scenario::custom(def, |_, b| {
            b.matchers.insert(
                "partial".into(),
                Arc::new(BatchMatcher {
                    covered,
                    deny: false,
                }),
            );
        })
        .await;
        s.turn("u", vec![call("a"), call("b")]).await;
        s.tool(0, "A").await;
        s.tool(1, "B").await;
        if covered == 1 {
            assert_eq!(s.bodies(), ["A", "B"]);
            assert!(s.said.lock().unwrap().is_empty());
            assert_eq!(s.count(), 2);
        } else {
            assert_eq!(s.history(), "UATTA");
            assert_eq!(*s.said.lock().unwrap(), ["batch"]);
            assert_eq!(s.count(), 1);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_required_guard_runs_before_an_earlier_hit_and_before_prepared_text() {
    let mut def = definition(r#"{"requiredMatchers":["guard"],"matcherMs":10}"#);
    def.pre = vec!["first".into(), "guard".into()];
    let s = Scenario::custom(def.clone(), |_, b| {
        b.matchers
            .insert("first".into(), Arc::new(Fixed(hit("unsafe"), 0)));
        b.matchers
            .insert("guard".into(), Arc::new(Fixed(Match::Miss, 30)));
    })
    .await;
    let r = s.user("u").await;
    advance(10).await;
    assert_eq!(r.completed().await.status, "REJECTED");
    advance(20).await;
    assert!(s.history().is_empty());
    assert!(s.said.lock().unwrap().is_empty());
    assert_eq!(s.count(), 0);
    def.pre.remove(0);
    let s = Scenario::custom(def, |_, b| {
        b.matchers.insert(
            "guard".into(),
            Arc::new(BatchMatcher {
                covered: 0,
                deny: true,
            }),
        );
    })
    .await;
    s.turn("u", vec![call("x")]).await;
    s.report(
        0,
        Report {
            prepared_text: Some("unsafe".into()),
            ..fact(ReportKind::Completed, "private")
        },
    )
    .await;
    assert_eq!(s.history(), "UA");
    assert!(s.said.lock().unwrap().is_empty());
    assert_eq!(s.count(), 1);
}

struct SilentGuard;
#[async_trait]
impl Hooks for SilentGuard {
    async fn before_round(&self, v: View, _: Duration, _: Live) -> PortResult<View> {
        if v.source == "T" {
            return Err(silence());
        }
        Ok(v)
    }
    async fn before_model_call(&self, i: RoundInput, _: Live) -> PortResult<RoundInput> {
        if i.view.origin_id == "blocked" {
            return Err(silence());
        }
        Ok(i)
    }
}
fn silence() -> PortError {
    PortError::RoundStop {
        reason: "silent".into(),
        safe: Some(Answer {
            silent: true,
            ..Default::default()
        }),
    }
}
#[tokio::test(start_paused = true)]
async fn explicit_silence_requires_a_frozen_input() {
    let s = Scenario::custom(definition("{}"), |_, b| b.hooks = Arc::new(SilentGuard)).await;
    let r = s.user("blocked").await;
    assert_eq!(r.completed().await.status, "COMMITTED");
    assert_eq!(s.history(), "UA");
    assert_eq!(s.count(), 0);
    s.turn("next", vec![call("x")]).await;
    s.tool(0, "private").await;
    assert_eq!(s.history(), "UAUA");
    assert_eq!(s.count(), 1);
    assert_eq!(*s.ends.lock().unwrap(), ["DENIED"]);
    assert!(s.said.lock().unwrap().is_empty());
}

struct LateGuard;
#[async_trait]
impl Hooks for LateGuard {
    async fn before_model_call(&self, _: RoundInput, _: Live) -> PortResult<RoundInput> {
        tokio::time::sleep(Duration::from_millis(20)).await;
        Err(PortError::RoundStop {
            reason: "late".into(),
            safe: Some(answer("stale", vec![])),
        })
    }
    async fn after_round(
        &self,
        _: RoundInput,
        a: Answer,
        _: Completion,
        _: Live,
    ) -> PortResult<Answer> {
        tokio::time::sleep(Duration::from_millis(40)).await;
        Ok(a)
    }
}

#[tokio::test(start_paused = true)]
async fn late_model_denial_cannot_replace_a_winner_in_finalization() {
    let mut def = definition("{}");
    def.race.push("winner".into());
    let s = Scenario::custom(def, |_, b| {
        b.matchers
            .insert("winner".into(), Arc::new(Fixed(hit("winner"), 10)));
        b.hooks = Arc::new(LateGuard);
    })
    .await;
    let r = s.user("u").await;
    advance(10).await;
    advance(10).await;
    assert!(s.history().is_empty());
    advance(30).await;
    assert_eq!(r.completed().await.status, "COMMITTED");
    assert_eq!(*s.said.lock().unwrap(), ["winner"]);
    assert_eq!(s.count(), 0);
}

#[tokio::test(start_paused = true)]
async fn only_the_required_matchers_own_timeout_can_pass() {
    struct Broken;
    #[async_trait]
    impl Matcher for Broken {
        async fn match_input(&self, _: RoundInput) -> PortResult<Match> {
            Err(PortError::invalid("failed"))
        }
    }
    let mut d = definition(
        r#"{"requiredMatchers":["guard"],"passOnMatcherTimeout":["guard"],"matcherMs":10}"#,
    );
    d.pre = vec!["guard".into()];
    for (matcher, pass) in [
        (
            Arc::new(Fixed(Match::Deny(None), 20)) as Arc<dyn Matcher>,
            true,
        ),
        (Arc::new(Fixed(Match::Deny(None), 0)), false),
        (Arc::new(Broken), false),
    ] {
        let s = Scenario::custom(d.clone(), |_, b| {
            b.matchers.insert("guard".into(), matcher);
        })
        .await;
        let r = s.user("user").await;
        advance(10).await;
        if pass {
            assert_eq!(s.count(), 1);
            advance(10).await;
            s.finish("ok", vec![]).await;
            assert_eq!(r.completed().await.status, "COMMITTED");
        } else {
            assert_eq!(r.completed().await.status, "REJECTED");
            assert_eq!(s.count(), 0);
        }
    }
    let s = Scenario::custom(d, |_, b| {
        b.matchers
            .insert("guard".into(), Arc::new(Fixed(Match::Miss, 30)));
    })
    .await;
    let r = s.session.submit(Input {
        remaining: Duration::from_millis(5),
        ..input("short")
    });
    pump().await;
    advance(6).await;
    assert_ne!(r.completed().await.status, "COMMITTED");
    assert_eq!(s.count(), 0);
}

#[tokio::test(start_paused = true)]
async fn timeout_pass_list_is_unique_required_and_disjoint_from_stop_on_error() {
    let ports = Arc::new(RecordingPorts::default());
    for config in [
        r#"{"passOnMatcherTimeout":"guard"}"#,
        r#"{"passOnMatcherTimeout":["guard"]}"#,
        r#"{"requiredMatchers":["guard"],"passOnMatcherTimeout":["guard","guard"]}"#,
        r#"{"requiredMatchers":["guard"],"passOnMatcherTimeout":["guard"],"stopOnError":["guard"]}"#,
    ] {
        let mut d = definition(config);
        d.pre = vec!["guard".into()];
        let mut b = ports.bindings();
        b.matchers
            .insert("guard".into(), Arc::new(Fixed(Match::Miss, 0)));
        assert!(SessionEngine::start(d, b).is_err(), "{config}");
    }
}
