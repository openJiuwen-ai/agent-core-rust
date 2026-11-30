use crate::{types::RunIdentity, Error, Result};
use chrono::{TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, str::FromStr};

pub trait Clock: Send + Sync {
    fn now(&self) -> i64;
}
pub struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> i64 {
        Utc::now().timestamp()
    }
}
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Target {
    pub instance_id: String,
    pub tenant_id: String,
    pub conversation_id: String,
    pub thread_id: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Binding {
    /// Trusted business identity, resolved by the adapter/Host, never the model.
    pub owner: String,
    pub target: Target,
}
impl Binding {
    pub fn validate(&self) -> Result<()> {
        if [
            &self.owner,
            &self.target.instance_id,
            &self.target.tenant_id,
            &self.target.conversation_id,
        ]
        .iter()
        .any(|x| x.trim().is_empty() || x.len() > 512)
        {
            return Err(Error::Invalid("empty or oversized binding".into()));
        }
        Ok(())
    }
    pub fn session_key(&self) -> String {
        // User-scoped group sessions avoid sharing another user's conversation.
        serde_json::to_string(self).expect("binding serializes")
    }
}
#[derive(Clone, Debug)]
pub struct VerifiedMessage {
    pub event_id: String,
    pub binding: Binding,
    pub text: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schedule {
    /// Legacy calendar expression (5/6 fields), or @at/@every/@after created
    /// by typed constructors. JSON uses explicit at/every/cron rules.
    pub expression: String,
    pub timezone: String,
}
impl Schedule {
    pub fn next_after(&self, now: i64) -> Result<i64> {
        if let Some(next) = self.non_calendar_next(now)? {
            return Ok(next);
        }
        if self.expression.len() > 256 {
            return Err(Error::Invalid("schedule expression too long".into()));
        }
        let count = self.expression.split_whitespace().count();
        if count != 5 && count != 6 {
            return Err(Error::Invalid("expected five or six cron fields".into()));
        }
        // The cron crate uses Sunday=1, whereas Unix cron uses Sunday=0.
        // Restrict day-of-week to '*' or numeric Unix lists/ranges and translate.
        let mut fields: Vec<String> = self
            .expression
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        let second = if count == 6 {
            fields.remove(0)
        } else {
            "0".into()
        };
        if fields[4] != "*" {
            let mut days = std::collections::BTreeSet::new();
            for part in fields[4].split(',') {
                let bounds: Vec<_> = part.split('-').collect();
                let a: u32 = bounds[0].parse().map_err(|_| {
                    Error::Invalid("weekday must be 0..6 or numeric range/list".into())
                })?;
                let b = if bounds.len() == 1 {
                    a
                } else if bounds.len() == 2 {
                    bounds[1]
                        .parse()
                        .map_err(|_| Error::Invalid("invalid weekday range".into()))?
                } else {
                    return Err(Error::Invalid("invalid weekday".into()));
                };
                if a > b || b > 6 {
                    return Err(Error::Invalid("weekday must be 0..6".into()));
                }
                for d in a..=b {
                    days.insert((d + 1).to_string());
                }
            }
            fields[4] = days.into_iter().collect::<Vec<_>>().join(",");
        }
        // Avoid silently differing Unix OR vs cron crate AND day semantics.
        if fields[2] != "*" && fields[4] != "*" {
            return Err(Error::Invalid(
                "specify day-of-month OR day-of-week, not both".into(),
            ));
        }
        let tz: chrono_tz::Tz = self
            .timezone
            .parse()
            .map_err(|_| Error::Invalid("invalid IANA timezone".into()))?;
        let rule = cron::Schedule::from_str(&format!("{second} {} *", fields.join(" ")))
            .map_err(|e| Error::Invalid(e.to_string()))?;
        let now = Utc
            .timestamp_opt(now, 0)
            .single()
            .ok_or_else(|| Error::Invalid("timestamp out of range".into()))?;
        rule.after(&now.with_timezone(&tz))
            .next()
            .map(|t| t.timestamp())
            .ok_or_else(|| Error::Invalid("schedule has no next occurrence".into()))
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct JobSpec {
    pub schedule: Schedule,
    pub prompt: String,
}
impl JobSpec {
    pub fn validate(&self, now: i64) -> Result<i64> {
        if self.prompt.trim().is_empty() || self.prompt.len() > 32_768 {
            return Err(Error::Invalid("invalid prompt length".into()));
        }
        self.schedule.next_after(now)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub revision: u64,
    pub enabled: bool,
    /// Trigger is exhausted; execution/delivery may still be pending or failed.
    #[serde(default)]
    pub finished: bool,
    pub spec: JobSpec,
    pub binding: Binding,
    pub next_fire: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum WorkSource {
    Inbox {
        event_key: String,
    },
    Cron {
        job_id: String,
        revision: u64,
        planned_at: i64,
    },
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum WorkStatus {
    Pending,
    Running,
    /// Handed to the Host UI; awaiting `complete_due` / `fail_due`.
    Dispatched,
    Completed,
    Failed,
    NeedsReview,
    Skipped,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkItem {
    /// Durable acceptance order, independent of second-resolution wall time.
    pub sequence: u64,
    pub id: String,
    pub identity: RunIdentity,
    pub binding: Binding,
    pub source: WorkSource,
    pub prompt: String,
    pub created_at: i64,
    pub status: WorkStatus,
    pub result: Option<String>,
    pub error: Option<String>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum DeliveryStatus {
    Pending,
    Sending,
    Delivered,
    Failed,
    NeedsReview,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Delivery {
    pub id: String,
    pub key: String,
    pub binding: Binding,
    pub text: String,
    pub status: DeliveryStatus,
    pub attempts: u32,
    pub next_retry: i64,
    pub receipt: Option<String>,
    pub error: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub schema_version: u32,
    pub revision: u64,
    pub jobs: BTreeMap<String, Job>,
    /// Inbox and occurrence records share a file, not a common ingress service.
    pub work: BTreeMap<String, WorkItem>,
    pub deliveries: BTreeMap<String, Delivery>,
    pub sessions: BTreeMap<String, String>,
    pub creation_keys: BTreeMap<String, (String, JobSpec, Binding)>,
}
impl Default for State {
    fn default() -> Self {
        Self {
            schema_version: 1,
            revision: 0,
            jobs: BTreeMap::new(),
            work: BTreeMap::new(),
            deliveries: BTreeMap::new(),
            sessions: BTreeMap::new(),
            creation_keys: BTreeMap::new(),
        }
    }
}
