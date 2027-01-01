//! 一代会话持有的值。所有时间均为从同一实例起点计算的单调纳秒。
use super::super::session_api::*;
use super::scheduler::Clock;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tokio_util::sync::CancellationToken;

pub(super) type Time = u64;

pub(super) fn after(now: Time, ms: u64) -> Time {
    now.saturating_add(ms.saturating_mul(1_000_000))
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum Resource {
    Model,
    Tool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CallPhase {
    Registered,
    WaitDependency,
    WaitCapacity,
    Dispatching,
    InFlight,
    CancelRequested,
    Terminal,
    Backoff,
}

#[derive(Clone, Debug)]
pub(super) struct Identity {
    pub(super) scope: Scope,
    pub(super) generation: u64,
    pub(super) instance: String,
}
impl Identity {
    pub(super) fn key(&self, serial: u64) -> String {
        format!("{}-{}-{}", self.instance, self.generation, serial)
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Catalog {
    pub(super) revision: u64,
    pub(super) by_name: HashMap<String, Strategy>,
}
#[derive(Clone, Debug)]
pub(super) struct Strategy {
    pub(super) executor: String,
    pub(super) policy: Policy,
}

#[derive(Debug)]
pub(super) struct Config {
    pub(super) da: bool,
    pub(super) version: u64,
    pub(super) step_budget: usize,
    pub(super) max_iterations: u32,
    pub(super) round_ms: u64,
    pub(super) tool_ms: u64,
    pub(super) tool_timeouts: HashMap<String, u64>,
    pub(super) prepare_ms: u64,
    pub(super) capacity_ms: u64,
    pub(super) model_ms: u64,
    pub(super) after_ms: u64,
    pub(super) concurrent_policy: bool,
    pub(super) b2_ms: u64,
    pub(super) merge: bool,
    pub(super) merge_bind_latest_input: bool,
    pub(super) window_ms: u64,
    pub(super) extend_ms: u64,
    pub(super) timeout_settle: bool,
    pub(super) tool_backoff_ms: u64,
    pub(super) interrupt_prefix: String,
    pub(super) generation: Generation,
    pub(super) lifecycle: Lifecycle,
}
impl Config {
    pub(super) fn budget(&self, name: &str) -> u64 {
        self.tool_timeouts
            .get(name)
            .copied()
            .unwrap_or(self.tool_ms)
    }
}
#[derive(Debug)]
pub(super) struct Generation {
    pub(super) required: Vec<String>,
    pub(super) pre: Vec<String>,
    pub(super) race: Vec<String>,
    pub(super) interrupt: bool,
    pub(super) ua_ms: u64,
    pub(super) ta_ms: u64,
    pub(super) matcher_ms: u64,
    pub(super) race_ms: u64,
    pub(super) retries: u32,
    pub(super) retry_ms: u64,
    pub(super) stop_on_error: HashSet<String>,
    pub(super) pass_on_matcher_timeout: HashSet<String>,
}
#[derive(Debug)]
pub(super) struct Lifecycle {
    pub(super) idle_ms: u64,
    pub(super) history_load_timeout_ms: u64,
    pub(super) drain_ms: u64,
    pub(super) ack_ms: u64,
    pub(super) retries: u32,
}

#[derive(Debug)]
pub(super) struct PendingWrite {
    pub(super) input_id: Option<String>,
    pub(super) revision: u64,
    pub(super) reply: Option<String>,
    pub(super) sealed: CancellationToken,
}

#[derive(Clone, Debug)]
pub(super) struct Frozen {
    pub(super) view: View,
    pub(super) items: Vec<Message>,
    pub(super) cut_seq: u64,
    pub(super) deadline: Time,
}

#[derive(Debug)]
pub(super) struct Authority {
    pub(super) until: Time,
    pub(super) revoked: CancellationToken,
    pub(super) started: AtomicBool,
    pub(super) completed: AtomicBool,
    pub(super) notified: AtomicBool,
    pub(super) prefix: Mutex<String>,
}
impl Authority {
    pub(super) fn new(until: Time) -> Arc<Self> {
        Arc::new(Self {
            until,
            revoked: CancellationToken::new(),
            started: false.into(),
            completed: false.into(),
            notified: false.into(),
            prefix: Mutex::default(),
        })
    }
    pub(super) fn valid(&self, now: Time) -> bool {
        now < self.until && !self.revoked.is_cancelled()
    }
    pub(super) fn live(self: &Arc<Self>, clock: Clock) -> Live {
        let authority = self.clone();
        Live(Arc::new(move || authority.valid(clock.now())))
    }
    pub(super) fn notify_once(&self) -> bool {
        self.started.load(Ordering::Acquire) && !self.notified.swap(true, Ordering::AcqRel)
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct Permit {
    // generation 在同一个智能体实例的两个容量池内唯一。
    pub(super) generation: u64,
    pub(super) resource: Resource,
    pub(super) number: u64,
}

#[derive(Clone, Debug)]
pub(super) struct Invocation {
    pub(super) identity: Arc<Identity>,
    pub(super) group: String,
    pub(super) plan: Call,
    pub(super) attempt: u32,
    pub(super) catalog: u64,
    pub(super) deadline: Time,
    pub(super) reply: Option<String>,
    pub(super) strategy: Strategy,
    pub(super) from_matcher: bool,
    pub(super) plan_source: String,
    pub(super) attributes: Attributes,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DeliveryKey {
    pub(super) group: String,
    pub(super) call_id: String,
    pub(super) attempt: u32,
    pub(super) delivery_id: String,
    pub(super) version: i64,
}
impl DeliveryKey {
    pub(super) fn from_wire(id: &str) -> String {
        if id.starts_with('~')
            || id.starts_with("window-")
            || matches!(id, "failure" | "attempt-error")
        {
            format!("~{id}")
        } else {
            id.into()
        }
    }
    pub(super) fn message_id(&self) -> String {
        fn component(value: &str) -> String {
            value.replace('%', "%25").replace('/', "%2F")
        }
        format!(
            "{}/t/{}/{}/{}/{}",
            self.group,
            component(&self.call_id),
            self.attempt,
            component(&self.delivery_id),
            self.version
        )
    }
}
#[derive(Clone, Debug)]
pub(super) struct Delivery {
    pub(super) key: DeliveryKey,
    pub(super) message: Message,
}

#[derive(Debug)]
pub(super) struct CallReceipt {
    pub(super) group: String,
    pub(super) attempt: u32,
    pub(super) reports: HashMap<DeliveryKey, ReportDigest>,
}

// 只保留带长度边界的投递证据，避免已结束的任务长期占用大块正文。
pub(super) type ReportDigest = [u64; 4];

// 归档可重写答复正文，重放时应比对原始答复。摘要仅在本进程内使用，不进入检查点。
pub(super) struct CommitReceipt {
    index: usize,
    silent: bool,
    original: Option<ReportDigest>,
}

impl CommitReceipt {
    pub(super) fn accepted(index: usize, answer: &Answer, archive: bool) -> Self {
        Self {
            index,
            silent: answer.silent,
            original: archive.then(|| Self::digest(answer)),
        }
    }
    fn digest(answer: &Answer) -> ReportDigest {
        use std::{
            hash::{BuildHasher, RandomState},
            sync::OnceLock,
        };
        static KEYS: OnceLock<[RandomState; 4]> = OnceLock::new();
        let keys = KEYS.get_or_init(|| std::array::from_fn(|_| RandomState::new()));
        std::array::from_fn(|i| keys[i].hash_one((&answer.text, answer.silent, &answer.calls)))
    }
    pub(super) fn matches(&self, snapshot: &Snapshot, answer: &Answer) -> bool {
        if let Some(digest) = self.original {
            return digest == Self::digest(answer);
        }
        let row = &snapshot.history[self.index];
        self.silent == answer.silent && row.content == answer.text && row.calls == answer.calls
    }
}
