use super::*;
#[tokio::test(start_paused = true)]
async fn callbacks_in_reverse_order_remain_bound_to_the_original_session() {
    let s = Scenario::new("{}").await;
    let mut tickets = vec![];
    let mut sessions = vec![];
    for i in 0..4 {
        let handle = s
            .agent
            .open_session(
                Scope {
                    session_id: i.to_string(),
                    ..scope()
                },
                Attributes::new(),
            )
            .await
            .unwrap();
        tickets.push(handle.submit(input("same")));
        sessions.push(handle);
        pump().await;
    }
    for i in (0..4).rev() {
        s.sinks.lock().unwrap()[i].accept(frame(1, &i.to_string(), vec![]));
        pump().await;
    }
    for ticket in tickets {
        assert_eq!(ticket.completed().await.version, 1);
    }
    for write in s.writes.lock().unwrap().iter() {
        assert_eq!(write.scope.session_id, write.segment[1].content);
    }
}

use futures::FutureExt;
use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
};

// 固定输入序列，失败时可按种子重放。逻辑完成与物理停止刻意分开调度。
struct Schedule {
    seed: usize,
    step: usize,
    next: usize,
    limit: usize,
    live: [usize; 2],
    events: Vec<Event>,
}
enum Event {
    Prefix(usize, usize, Frame),
    Frame(usize, Option<usize>, Frame),
    Report(usize, Option<usize>, Report),
    Stop(usize, usize),
}
impl Schedule {
    fn pick(&mut self, n: usize) -> usize {
        let mut h = DefaultHasher::new();
        (self.seed, self.step).hash(&mut h);
        self.step += 1;
        h.finish() as usize % n
    }
    fn collect(&mut self, s: &Scenario) {
        let starts = s.starts.lock().unwrap();
        while let Some(&start) = starts.get(self.next) {
            let stop = self.next;
            self.next += 1;
            let slot = match start {
                Start::Model(i) => {
                    let requests = s.requests.lock().unwrap();
                    let r = &requests[i];
                    let calls = if r.tools_allowed
                        && r.view.source == "U"
                        && (r.view.origin_id == "after-stops" || self.pick(2) == 1)
                    {
                        vec![call(&format!("c{i}")), call(&format!("d{i}"))]
                    } else {
                        vec![]
                    };
                    let mut f = frame(1, &format!("text{i}"), calls);
                    if self.pick(2) == 0 {
                        f.seq = 2;
                        self.events.push(Event::Prefix(i, stop, f));
                    } else {
                        self.events.push(Event::Frame(i, Some(stop), f));
                    }
                    0
                }
                Start::Tool(i) => {
                    let exec = &s.calls.lock().unwrap()[i];
                    let end = Report {
                        version: 2,
                        ..fact(
                            ReportKind::Completed,
                            &format!("done-{}", exec.call.call_id),
                        )
                    };
                    if self.pick(2) == 0 {
                        let progress = fact(ReportKind::Working, "working");
                        s.bound.lock().unwrap()[i].report(progress.clone());
                        self.events.push(Event::Report(i, None, progress));
                    }
                    self.events.push(Event::Report(i, Some(stop), end));
                    1
                }
            };
            self.live[slot] += 1;
            assert!(
                self.live[slot] <= self.limit,
                "seed={} slot={slot} stop={stop}",
                self.seed
            );
        }
    }
    fn deliver(&mut self, s: &Scenario) {
        let n = self.pick(self.events.len());
        match self.events.swap_remove(n) {
            Event::Prefix(i, stop, f) => {
                s.sinks.lock().unwrap()[i].accept(Frame {
                    seq: 1,
                    text_delta: "te".into(),
                    has_tool_delta: false,
                    final_answer: None,
                });
                self.events.push(Event::Frame(i, Some(stop), f));
            }
            Event::Frame(i, stop, f) => {
                s.sinks.lock().unwrap()[i].accept(f.clone());
                if let Some(stop) = stop {
                    self.events.push(Event::Frame(i, None, f));
                    self.events.push(Event::Stop(0, stop));
                }
            }
            Event::Report(i, stop, r) => {
                s.bound.lock().unwrap()[i].report(r.clone());
                if let Some(stop) = stop {
                    self.events.push(Event::Report(i, None, r));
                    self.events.push(Event::Stop(1, stop));
                }
            }
            Event::Stop(slot, i) => {
                self.live[slot] -= 1;
                s.stop(i, "STOPPED");
            }
        }
    }
    async fn settle(&mut self, s: &Scenario) {
        for _ in 0..512 {
            pump().await;
            self.collect(s);
            if self.events.is_empty() {
                assert_eq!(self.live, [0, 0], "seed={}", self.seed);
                return;
            }
            self.deliver(s);
        }
        panic!("seed={} outstanding={}", self.seed, self.events.len());
    }
    fn verify(&self, s: &Scenario) {
        let mut plans = HashSet::new();
        let mut commits = HashSet::new();
        let mut rev = HashMap::new();
        let mut deliveries = HashSet::new();
        for w in s.writes.lock().unwrap().iter() {
            let id = &w.scope.session_id;
            assert!(
                commits.insert(w.commit_id.clone()),
                "seed={} {w:?}",
                self.seed
            );
            assert_eq!(w.expected_revision, w.revision - 1);
            assert!(rev
                .entry(id.clone())
                .or_insert_with(HashSet::new)
                .insert(w.revision));
            for m in &w.segment {
                for c in &m.calls {
                    assert!(plans.insert((id.clone(), c.call_id.clone())));
                }
                if m.role == "T" {
                    let delivery = (
                        id.clone(),
                        m.call_id.clone(),
                        m.delivery_id.clone(),
                        m.version,
                    );
                    assert!(deliveries.insert(delivery), "seed={} {m:?}", self.seed);
                }
            }
        }
        for revisions in rev.values() {
            assert_eq!(
                revisions.iter().copied().max(),
                Some(revisions.len() as u64),
                "seed={}",
                self.seed
            );
        }
        for c in s.calls.lock().unwrap().iter() {
            assert!(
                plans.remove(&(c.scope.session_id.clone(), c.call.call_id.clone())),
                "seed={} {c:?}",
                self.seed
            );
        }
        let mut epochs = HashSet::new();
        for r in s.requests.lock().unwrap().iter() {
            assert!(
                epochs.insert((r.view.generation, r.view.epoch)),
                "seed={} {}",
                self.seed,
                r.view.epoch
            );
        }
    }
}

#[tokio::test(start_paused = true)]
async fn reordered_callbacks_preserve_leases_receipts_and_commit_identity() {
    for seed in 0..64 {
        let limit = 1 + seed % 3;
        let mut schedule = Schedule {
            seed,
            step: 0,
            next: 0,
            limit,
            live: [0; 2],
            events: vec![],
        };
        let config = serde_json::json!({
            "stepBudget":1+seed%4,"maxConcurrentModelCalls":limit,"maxConcurrentToolCalls":limit,
            "uaWaitMs":16,"taWaitMs":12,"mergeJudgmentEnabled":seed%2==0,"mergeWaitMs":25,
            "mergeWindowExtendMs":13,"toolMs":200,"modelMs":120,"capacityMs":44
        });
        let s = Scenario::new(&config.to_string()).await;
        let other = s
            .agent
            .open_session(
                Scope {
                    session_id: "other".into(),
                    ..scope()
                },
                Attributes::new(),
            )
            .await
            .unwrap();
        let mut tickets = vec![];
        for i in 0..30 {
            let dest = if schedule.pick(2) == 0 {
                &s.session
            } else {
                &other
            };
            let id = format!("ask{i}");
            tickets.push((dest.submit(input(&id)), dest.submit(input(&id))));
            for _ in 0..schedule.pick(16) {
                for _ in 0..schedule.pick(12) {
                    tokio::task::yield_now().await;
                }
                schedule.collect(&s);
                if !schedule.events.is_empty() && schedule.pick(3) != 0 {
                    schedule.deliver(&s);
                }
                if schedule.pick(6) == 0 {
                    tokio::time::advance(Duration::from_millis(schedule.pick(11) as u64)).await;
                }
            }
            if schedule.pick(8) == 0 {
                dest.cancel(Target::Input(id), "cancel").await;
            }
            let count = s.calls.lock().unwrap().len();
            if count > 0 && schedule.pick(8) == 0 {
                let id = s.calls.lock().unwrap()[schedule.pick(count)]
                    .call
                    .call_id
                    .clone();
                dest.cancel(Target::Call(id), "stop").await;
            }
        }
        for _ in 0..12 {
            schedule.settle(&s).await;
            advance(1000).await;
        }
        schedule.settle(&s).await;
        for (a, b) in tickets {
            let admitted = a
                .admitted()
                .now_or_never()
                .unwrap_or_else(|| panic!("admission {seed} {}", a.input_id));
            let completed = a
                .completed()
                .now_or_never()
                .unwrap_or_else(|| panic!("completion {seed} {}", a.input_id));
            assert_eq!(Some(admitted), b.admitted().now_or_never());
            assert_eq!(Some(completed), b.completed().now_or_never());
        }
        let before = s.calls.lock().unwrap().len();
        let last = s.session.submit(input("after-stops"));
        schedule.settle(&s).await;
        assert_eq!(
            last.completed().now_or_never().unwrap().status,
            "COMMITTED",
            "seed={seed}"
        );
        assert_eq!(s.calls.lock().unwrap().len(), before + 2, "seed={seed}");
        assert!(s.session.released().now_or_never().is_none());
        assert!(other.released().now_or_never().is_none());
        schedule.verify(&s);
        assert_eq!(s.agent.stop("CANCEL").await.status, "APPLIED");
    }
}
