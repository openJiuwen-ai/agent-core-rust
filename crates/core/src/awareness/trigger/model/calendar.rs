//! 日历条件族（Java `CalendarScheduleCondition` sealed interface +
//! `DailySchedule` / `WeeklySchedule` / `MonthlySchedule` / `YearlySchedule`）。
//!
//! 在显式 IANA 时区上求值（`chrono_tz::Tz`，Java `ZoneId` 的对应物）。
//! DST 语义逐点对齐 Java：落在 DST gap 的本地时间被跳过；
//! 重叠（overlap）时确定性地取较早的 offset。

use chrono::{
    DateTime, Datelike, LocalResult, Month, NaiveDate, NaiveDateTime, NaiveTime, Timelike, Utc,
    Weekday,
};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use crate::awareness::errors::AwarenessError;

/// 日历条件（Java `CalendarScheduleCondition` 的四实现，收敛为一个 enum；
/// wire 上是 `{"cadence":"daily", ...}` 形状的 tagged enum）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "cadence",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CalendarSchedule {
    /// 每天（Java `DailySchedule`）。
    Daily { local_time: NaiveTime, timezone: Tz },
    /// 每周若干天（Java `WeeklySchedule`）。
    Weekly {
        days: HashSet<Weekday>,
        local_time: NaiveTime,
        timezone: Tz,
    },
    /// 每月某日（Java `MonthlySchedule`；`day_of_month` 1..=31，
    /// 短月没有该日则跳过该月）。
    Monthly {
        day_of_month: u8,
        local_time: NaiveTime,
        timezone: Tz,
    },
    /// 每年某日（Java `YearlySchedule`；2/29 在平年被跳过）。
    Yearly {
        month: Month,
        day_of_month: u8,
        local_time: NaiveTime,
        timezone: Tz,
    },
}

impl CalendarSchedule {
    pub fn new_daily(local_time: NaiveTime, timezone: Tz) -> Result<Self, AwarenessError> {
        require_minute_precision(local_time)?;
        Ok(CalendarSchedule::Daily {
            local_time,
            timezone,
        })
    }

    pub fn new_weekly(
        days: HashSet<Weekday>,
        local_time: NaiveTime,
        timezone: Tz,
    ) -> Result<Self, AwarenessError> {
        if days.is_empty() {
            return Err(AwarenessError::InvalidContract(
                "days must not be empty".into(),
            ));
        }
        require_minute_precision(local_time)?;
        Ok(CalendarSchedule::Weekly {
            days,
            local_time,
            timezone,
        })
    }

    pub fn new_monthly(
        day_of_month: u8,
        local_time: NaiveTime,
        timezone: Tz,
    ) -> Result<Self, AwarenessError> {
        if !(1..=31).contains(&day_of_month) {
            return Err(AwarenessError::InvalidContract(
                "dayOfMonth must be 1..31".into(),
            ));
        }
        require_minute_precision(local_time)?;
        Ok(CalendarSchedule::Monthly {
            day_of_month,
            local_time,
            timezone,
        })
    }

    pub fn new_yearly(
        month: Month,
        day_of_month: u8,
        local_time: NaiveTime,
        timezone: Tz,
    ) -> Result<Self, AwarenessError> {
        // Java 用 Month.maxLength()（闰年最大长度——2 月 29 合法，平年在
        // next_occurrence 里跳过）。
        if day_of_month < 1 || day_of_month > month_max_length(month) {
            return Err(AwarenessError::InvalidContract(
                "dayOfMonth is invalid for month".into(),
            ));
        }
        require_minute_precision(local_time)?;
        Ok(CalendarSchedule::Yearly {
            month,
            day_of_month,
            local_time,
            timezone,
        })
    }

    /// 本地时刻（Java `CalendarScheduleCondition.localTime()`）。
    pub fn local_time(&self) -> NaiveTime {
        match self {
            CalendarSchedule::Daily { local_time, .. }
            | CalendarSchedule::Weekly { local_time, .. }
            | CalendarSchedule::Monthly { local_time, .. }
            | CalendarSchedule::Yearly { local_time, .. } => *local_time,
        }
    }

    /// 显式时区（Java `CalendarScheduleCondition.timezone()`）。
    pub fn timezone(&self) -> Tz {
        match self {
            CalendarSchedule::Daily { timezone, .. }
            | CalendarSchedule::Weekly { timezone, .. }
            | CalendarSchedule::Monthly { timezone, .. }
            | CalendarSchedule::Yearly { timezone, .. } => *timezone,
        }
    }

    /// `after` 之后（严格大于）的下一次出现；日历值不存在（短月 / 平年
    /// 2/29 / DST gap 整日）时跳过。Java 找不到时抛 `IllegalStateException`，
    /// Rust 返回 `None`。
    pub fn next_occurrence(&self, after: &DateTime<Utc>) -> Option<DateTime<Utc>> {
        match self {
            CalendarSchedule::Daily {
                local_time,
                timezone,
            } => {
                let mut date = after.with_timezone(timezone).date_naive();
                for _ in 0..366 {
                    let candidate = to_instant(NaiveDateTime::new(date, *local_time), *timezone);
                    if candidate.is_some_and(|c| c > *after) {
                        return candidate;
                    }
                    date = date.succ_opt()?;
                }
                None
            }
            CalendarSchedule::Weekly {
                days,
                local_time,
                timezone,
            } => {
                let mut date = after.with_timezone(timezone).date_naive();
                for _ in 0..8 {
                    if days.contains(&date.weekday()) {
                        let candidate =
                            to_instant(NaiveDateTime::new(date, *local_time), *timezone);
                        if candidate.is_some_and(|c| c > *after) {
                            return candidate;
                        }
                    }
                    date = date.succ_opt()?;
                }
                None
            }
            CalendarSchedule::Monthly {
                day_of_month,
                local_time,
                timezone,
            } => {
                let local = after.with_timezone(timezone);
                let mut year = local.year();
                let mut m = local.month();
                for _ in 0..2400 {
                    if (*day_of_month as u32) <= days_in_month(year, m) {
                        if let Some(date) = NaiveDate::from_ymd_opt(year, m, *day_of_month as u32) {
                            let candidate =
                                to_instant(NaiveDateTime::new(date, *local_time), *timezone);
                            if candidate.is_some_and(|c| c > *after) {
                                return candidate;
                            }
                        }
                    }
                    m += 1;
                    if m > 12 {
                        m = 1;
                        year += 1;
                    }
                }
                None
            }
            CalendarSchedule::Yearly {
                month: m,
                day_of_month,
                local_time,
                timezone,
            } => {
                let mut year = after.with_timezone(timezone).year();
                for _ in 0..400 {
                    let leap = is_leap(year);
                    if !leap && *m == Month::February && *day_of_month == 29 {
                        year += 1;
                        continue;
                    }
                    if let Some(date) =
                        NaiveDate::from_ymd_opt(year, m.number_from_month(), *day_of_month as u32)
                    {
                        let candidate =
                            to_instant(NaiveDateTime::new(date, *local_time), *timezone);
                        if candidate.is_some_and(|c| c > *after) {
                            return candidate;
                        }
                    }
                    year += 1;
                }
                None
            }
        }
    }
}

/// Java `DailySchedule.toInstant`：DST gap（无有效 offset）→ None（跳过）；
/// overlap（两个有效 offset）→ 取较早（对应 Java `offsets.get(0)`）。
fn to_instant(local: NaiveDateTime, tz: Tz) -> Option<DateTime<Utc>> {
    match local.and_local_timezone(tz) {
        LocalResult::None => None,
        LocalResult::Single(dt) => Some(dt.with_timezone(&Utc)),
        LocalResult::Ambiguous(earlier, _later) => Some(earlier.with_timezone(&Utc)),
    }
}

fn require_minute_precision(time: NaiveTime) -> Result<(), AwarenessError> {
    if time.second() != 0 || time.nanosecond() != 0 {
        return Err(AwarenessError::InvalidContract(
            "time must have minute precision".into(),
        ));
    }
    Ok(())
}

/// Java `Month.maxLength()`（闰年最大天数）。
fn month_max_length(month: Month) -> u8 {
    match month {
        Month::February => 29,
        Month::January
        | Month::March
        | Month::May
        | Month::July
        | Month::August
        | Month::October
        | Month::December => 31,
        _ => 30,
    }
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const UTC: Tz = Tz::Etc__UTC;
    const TIME: NaiveTime = NaiveTime::from_hms_opt(9, 30, 0).unwrap();

    fn instant(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn daily_finds_the_next_local_time_in_the_explicit_zone() {
        let schedule = CalendarSchedule::new_daily(TIME, UTC).expect("valid");
        assert_eq!(
            schedule.next_occurrence(&instant("2026-08-20T09:29:59Z")),
            Some(instant("2026-08-20T09:30:00Z"))
        );
        assert_eq!(
            schedule.next_occurrence(&instant("2026-08-20T09:30:00Z")),
            Some(instant("2026-08-21T09:30:00Z"))
        );
    }

    #[test]
    fn weekly_monthly_and_yearly_skip_dates_that_do_not_exist() {
        let weekly =
            CalendarSchedule::new_weekly(HashSet::from([Weekday::Mon]), TIME, UTC).expect("valid");
        assert_eq!(
            weekly.next_occurrence(&instant("2026-08-17T09:30:00Z")),
            Some(instant("2026-08-24T09:30:00Z"))
        );

        let monthly = CalendarSchedule::new_monthly(31, TIME, UTC).expect("valid");
        assert_eq!(
            monthly.next_occurrence(&instant("2026-02-01T00:00:00Z")),
            Some(instant("2026-03-31T09:30:00Z"))
        );

        let yearly = CalendarSchedule::new_yearly(Month::February, 29, TIME, UTC).expect("valid");
        assert_eq!(
            yearly.next_occurrence(&instant("2025-03-01T00:00:00Z")),
            Some(instant("2028-02-29T09:30:00Z"))
        );
    }

    #[test]
    fn constructors_reject_invalid_calendar_values() {
        // Java: null localTime → 分钟精度校验缺值；Rust 无 null，等价断言只验
        // 分钟精度与结构约束。
        assert!(CalendarSchedule::new_weekly(HashSet::new(), TIME, UTC).is_err());
        assert!(CalendarSchedule::new_monthly(0, TIME, UTC).is_err());
        assert!(CalendarSchedule::new_yearly(Month::April, 31, TIME, UTC).is_err());
    }

    #[test]
    fn constructors_reject_sub_minute_times() {
        let with_seconds = NaiveTime::from_hms_opt(9, 30, 1).unwrap();
        let with_nanos = NaiveTime::from_hms_nano_opt(9, 30, 0, 1).unwrap();

        assert!(CalendarSchedule::new_daily(with_seconds, UTC).is_err());
        assert!(
            CalendarSchedule::new_weekly(HashSet::from([Weekday::Mon]), with_nanos, UTC).is_err()
        );
        assert!(CalendarSchedule::new_monthly(1, with_seconds, UTC).is_err());
        assert!(CalendarSchedule::new_yearly(Month::January, 1, with_nanos, UTC).is_err());
    }

    #[test]
    fn schedules_expose_the_dedicated_calendar_contract() {
        // Java: instanceof CalendarScheduleCondition + localTime()/timezone()。
        for schedule in [
            CalendarSchedule::new_daily(TIME, UTC).unwrap(),
            CalendarSchedule::new_weekly(HashSet::from([Weekday::Mon]), TIME, UTC).unwrap(),
            CalendarSchedule::new_monthly(1, TIME, UTC).unwrap(),
            CalendarSchedule::new_yearly(Month::January, 1, TIME, UTC).unwrap(),
        ] {
            assert_eq!(schedule.local_time(), TIME);
            assert_eq!(schedule.timezone(), UTC);
        }
    }

    #[test]
    fn schedules_skip_dst_gaps_and_choose_the_earlier_offset_for_overlaps() {
        let new_york = Tz::America__New_York;
        let gap = CalendarSchedule::new_daily(NaiveTime::from_hms_opt(2, 30, 0).unwrap(), new_york)
            .expect("valid");
        let overlap =
            CalendarSchedule::new_daily(NaiveTime::from_hms_opt(1, 30, 0).unwrap(), new_york)
                .expect("valid");

        // 2026-03-08 02:30 不存在（spring forward）；下一个有效是 03-09 02:30 EDT
        // = 06:30Z。2026-11-01 01:30 出现两次（fall back）；取较早的 EDT = 05:30Z。
        assert_eq!(
            gap.next_occurrence(&instant("2026-03-07T12:00:00Z")),
            Some(instant("2026-03-09T06:30:00Z"))
        );
        assert_eq!(
            overlap.next_occurrence(&instant("2026-11-01T04:00:00Z")),
            Some(instant("2026-11-01T05:30:00Z"))
        );
    }
}
