//! Three time rules, independent of Host/UI. The original Schedule struct and
//! five-field cron literals remain source compatible; typed JSON is preferred.
use crate::{model::Schedule, Error, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum ScheduleRule {
    At {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
        /// Input convenience only; JobService resolves this once at acceptance.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delay_seconds: Option<u64>,
        #[serde(default = "utc")]
        timezone: String,
    },
    Every {
        every_seconds: u64,
        #[serde(default = "utc")]
        timezone: String,
    },
    Cron {
        expression: String,
        timezone: String,
    },
}
fn utc() -> String {
    "UTC".into()
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Input {
    Typed(ScheduleRule),
    Legacy(Legacy),
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Legacy {
    expression: String,
    timezone: String,
}

impl<'de> Deserialize<'de> for Schedule {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        match Input::deserialize(d)? {
            Input::Legacy(s) => Ok(Self {
                expression: s.expression,
                timezone: s.timezone,
            }),
            Input::Typed(s) => s.try_into().map_err(serde::de::Error::custom),
        }
    }
}
impl Serialize for Schedule {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.rule().map_err(serde::ser::Error::custom)?.serialize(s)
    }
}
impl TryFrom<ScheduleRule> for Schedule {
    type Error = Error;
    fn try_from(rule: ScheduleRule) -> Result<Self> {
        let (mut schedule, timezone) = match rule {
            ScheduleRule::At {
                at: Some(at),
                delay_seconds: None,
                timezone,
            } => {
                let date = DateTime::parse_from_rfc3339(&at)
                    .map_err(|_| Error::Invalid("at requires RFC3339 with UTC offset".into()))?;
                if date.timestamp_subsec_nanos() != 0 {
                    return Err(Error::Invalid("at must use whole seconds".into()));
                }
                (Self::at(date.timestamp())?, timezone)
            }
            ScheduleRule::At {
                at: None,
                delay_seconds: Some(delay),
                timezone,
            } => (Self::after(delay)?, timezone),
            ScheduleRule::At { .. } => {
                return Err(Error::Invalid(
                    "at requires exactly one of at or delay_seconds".into(),
                ))
            }
            ScheduleRule::Every {
                every_seconds,
                timezone,
            } => (Self::every(every_seconds)?, timezone),
            ScheduleRule::Cron {
                expression,
                timezone,
            } => {
                if expression.trim_start().starts_with('@') {
                    return Err(Error::Invalid("cron requires a calendar expression".into()));
                }
                (
                    Self {
                        expression,
                        timezone: timezone.clone(),
                    },
                    timezone,
                )
            }
        };
        schedule.timezone = timezone;
        Ok(schedule)
    }
}
fn seconds(value: u64) -> Result<i64> {
    if value == 0 {
        return Err(Error::Invalid("seconds must be positive".into()));
    }
    i64::try_from(value).map_err(|_| Error::Invalid("seconds overflow".into()))
}
fn timestamp(value: i64) -> Result<DateTime<Utc>> {
    DateTime::from_timestamp(value, 0)
        .ok_or_else(|| Error::Invalid("timestamp out of range".into()))
}
impl Schedule {
    pub fn at(unix_seconds: i64) -> Result<Self> {
        let at = timestamp(unix_seconds)?.to_rfc3339_opts(SecondsFormat::Secs, true);
        Ok(Self {
            expression: format!("@at {at}"),
            timezone: utc(),
        })
    }
    pub fn every(every_seconds: u64) -> Result<Self> {
        seconds(every_seconds)?;
        Ok(Self {
            expression: format!("@every {every_seconds}"),
            timezone: utc(),
        })
    }
    pub fn after(delay_seconds: u64) -> Result<Self> {
        seconds(delay_seconds)?;
        Ok(Self {
            expression: format!("@after {delay_seconds}"),
            timezone: utc(),
        })
    }
    pub fn rule(&self) -> Result<ScheduleRule> {
        let tz = self.timezone.clone();
        if let Some(at) = self.expression.strip_prefix("@at ") {
            let date = DateTime::parse_from_rfc3339(at)
                .map_err(|_| Error::Invalid("invalid at".into()))?;
            if date.timestamp_subsec_nanos() != 0 {
                return Err(Error::Invalid("at must use whole seconds".into()));
            }
            return Ok(ScheduleRule::At {
                at: Some(at.into()),
                delay_seconds: None,
                timezone: tz,
            });
        }
        for (prefix, relative) in [("@every ", false), ("@after ", true)] {
            if let Some(n) = self.expression.strip_prefix(prefix) {
                let n: u64 = n
                    .parse()
                    .map_err(|_| Error::Invalid("invalid seconds".into()))?;
                seconds(n)?;
                return Ok(if relative {
                    ScheduleRule::At {
                        at: None,
                        delay_seconds: Some(n),
                        timezone: tz,
                    }
                } else {
                    ScheduleRule::Every {
                        every_seconds: n,
                        timezone: tz,
                    }
                });
            }
        }
        Ok(ScheduleRule::Cron {
            expression: self.expression.clone(),
            timezone: tz,
        })
    }
    pub fn is_once(&self) -> bool {
        self.expression.starts_with("@at ") || self.expression.starts_with("@after ")
    }
    pub(crate) fn resolve(&self, now: i64) -> Result<Self> {
        if let ScheduleRule::At {
            delay_seconds: Some(_),
            ..
        } = self.rule()?
        {
            let mut schedule = Self::at(self.next_after(now)?)?;
            schedule.timezone = self.timezone.clone();
            Ok(schedule)
        } else {
            Ok(self.clone())
        }
    }
    pub(crate) fn non_calendar_next(&self, now: i64) -> Result<Option<i64>> {
        self.timezone
            .parse::<chrono_tz::Tz>()
            .map_err(|_| Error::Invalid("invalid IANA timezone".into()))?;
        let next = match self.rule()? {
            ScheduleRule::At { at: Some(at), .. } => {
                DateTime::parse_from_rfc3339(&at).unwrap().timestamp()
            }
            ScheduleRule::At {
                delay_seconds: Some(n),
                ..
            }
            | ScheduleRule::Every {
                every_seconds: n, ..
            } => now
                .checked_add(seconds(n)?)
                .ok_or_else(|| Error::Invalid("timestamp overflow".into()))?,
            ScheduleRule::Cron { .. } => return Ok(None),
            _ => return Err(Error::Invalid("invalid at rule".into())),
        };
        timestamp(next)?;
        if next <= now {
            return Err(Error::Invalid("at must be in the future".into()));
        }
        Ok(Some(next))
    }
    /// Advance a recurring task from its planned slot, skipping missed slots
    /// without drifting an interval to worker completion or polling time.
    pub(crate) fn advance(&self, planned: i64, now: i64) -> Result<Option<i64>> {
        if self.is_once() {
            return Ok(None);
        }
        if let ScheduleRule::Every { every_seconds, .. } = self.rule()? {
            let period = i128::from(seconds(every_seconds)?);
            let steps = (i128::from(now) - i128::from(planned)).max(0) / period + 1;
            let next = i64::try_from(i128::from(planned) + steps * period)
                .map_err(|_| Error::Invalid("timestamp overflow".into()))?;
            timestamp(next)?;
            return Ok(Some(next));
        }
        self.next_after(now).map(Some)
    }
}

/// Shared model-facing schema for create and update. Legacy JSON remains
/// readable, but new calls must explicitly choose the time rule.
pub fn schedule_schema() -> serde_json::Value {
    use serde_json::json;
    json!({"oneOf":[
        {"type":"object","additionalProperties":false,"required":["kind","at"],"properties":{
            "kind":{"const":"at"},"at":{"type":"string","description":"Future RFC3339 instant with explicit UTC offset, whole seconds"},"timezone":{"type":"string"}}},
        {"type":"object","additionalProperties":false,"required":["kind","delay_seconds"],"properties":{
            "kind":{"const":"at"},"delay_seconds":{"type":"integer","minimum":1,"description":"Delay from acceptance, seconds; use 600 for ten minutes later. Executes once."},"timezone":{"type":"string"}}},
        {"type":"object","additionalProperties":false,"required":["kind","every_seconds"],"properties":{
            "kind":{"const":"every"},"every_seconds":{"type":"integer","minimum":1,"description":"Fixed interval in seconds. Repeats until paused/deleted."},"timezone":{"type":"string"}}},
        {"type":"object","additionalProperties":false,"required":["kind","expression","timezone"],"properties":{
            "kind":{"const":"cron"},"expression":{"type":"string","description":"6 fields: second minute hour day month weekday; 5 fields default second=0; weekday 0=Sunday in both formats"},"timezone":{"type":"string","description":"IANA timezone, e.g. Asia/Shanghai"}}}
    ]})
}
