//! 时间源测试族（Java `ScheduledTimeSourceTest`，7 用例逐条对齐）。
//!
//! Java 测试直连真 `SqliteTriggerStore`（`@TempDir` 文件库——第二连接直写
//! 的 overlap 用例要求跨连接可见），本文件同构：手搓临时路径 + 文件库
//!（`temp_db_path`，仓内无 tempfile 依赖）。Java `newStore` 里的
//! `PRAGMA busy_timeout = 5000` 已由 store 构造器的 `configure_pragmas`
//! 内建（busy_timeout / WAL / foreign_keys），不重复设置。
//!
//! Java 测试只走 `tick` 单步（executor 从未被 start），teardown 的
//! `source.stop()` / `executor.shutdownNow()` 因此不迁移；tokio 循环机器
//! （`select!` + watch，D3）在 Java 无对应用例，另有两个 Rust 独有防线
//! 用例覆盖起停与 notify 的唤醒打断。

use chrono::{DateTime, TimeZone, Utc};
use chrono_tz::Tz;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crate::awareness::trigger::model::{
    ToolAction, TriggerAction, TriggerCondition, TriggerDefinition, TriggerDefinitionBuilder,
    TriggerRunStatus,
};
use crate::awareness::trigger::source::{
    MutableClock, ScheduledTimeSource, StoreBackedTimeSourceContext, TimeSource,
};
use crate::awareness::trigger::store::sqlite::SqliteTriggerStore;
use crate::awareness::trigger::store::TriggerStore;

/// Java `TIMEZONE = ZoneId.of("Asia/Shanghai")`。
const TIMEZONE: Tz = Tz::Asia__Shanghai;
/// Java `INTERVAL = Duration.ofSeconds(60)`（FixedInterval 的毫秒口径）。
const INTERVAL_MS: i64 = 60_000;

/// Java `NOW = Instant.parse("2026-08-20T10:00:00Z")`。
fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 8, 20, 10, 0, 0).unwrap()
}

/// `NOW + seconds(n)`。
fn at(secs: i64) -> DateTime<Utc> {
    now() + chrono::Duration::seconds(secs)
}

struct Fixture {
    clock: Arc<MutableClock>,
    store: Arc<SqliteTriggerStore>,
    source: ScheduledTimeSource,
    db: String,
}

/// Java `setUp`：文件库 + `MutableClock(NOW, UTC)` + 1s poll + claimLimit 16。
/// poll_interval 参数化供 async 防线用例调档。
fn fixture(poll_interval: Duration) -> Fixture {
    let db = temp_db_path();
    let clock = Arc::new(MutableClock::new(now()));
    let conn = Connection::open(&db).expect("open db file");
    let store = Arc::new(SqliteTriggerStore::with_clock(conn, clock.clone()).expect("open store"));
    let context = Arc::new(StoreBackedTimeSourceContext::new(store.clone()));
    let source =
        ScheduledTimeSource::new(context, clock.clone(), poll_interval, 16).expect("source");
    Fixture {
        clock,
        store,
        source,
        db,
    }
}

fn temp_db_path() -> String {
    let name = format!(
        "jiuwen-awareness-timesource-{}.sqlite",
        uuid::Uuid::new_v4()
    );
    std::env::temp_dir()
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// Java `resetNextFireAtDirectly`：第二连接直写回拨 nextFireAt 且不抬
/// revision，让 occurrence key（triggerId#revision#scheduledAtMs）撞上已有
/// 键（WAL 下跨连接可见）。
fn reset_next_fire_at_directly(db: &str, trigger_id: &str, epoch_millis: i64) {
    let conn = Connection::open(db).expect("open second connection");
    conn.execute(
        "UPDATE trigger_definitions SET next_fire_at_ms=?1, enabled=1 WHERE trigger_id=?2",
        params![epoch_millis, trigger_id],
    )
    .expect("reset nextFireAt directly");
}

fn base_builder(trigger_id: &str) -> TriggerDefinitionBuilder {
    TriggerDefinition::builder()
        .trigger_id(trigger_id)
        .owner_id("person-1")
        .device_id("car-1")
        .session_id("session-1")
        .delivery_key("person-1:car-1")
        .name(trigger_id)
        .action(TriggerAction::Tool(ToolAction::approved(
            "echo",
            HashMap::new(),
        )))
        .enabled(true)
        .created_at(Some(now()))
        .updated_at(Some(now()))
}

/// Java `onceDefinition(triggerId, runAt)`。
fn once_definition(trigger_id: &str, run_at: DateTime<Utc>) -> TriggerDefinition {
    base_builder(trigger_id)
        .condition(TriggerCondition::Once {
            run_at,
            timezone: TIMEZONE,
        })
        .next_fire_at(Some(run_at))
        .build()
}

/// Java `intervalDefinition(triggerId, INTERVAL, anchor)`。
fn interval_definition(trigger_id: &str, anchor: DateTime<Utc>) -> TriggerDefinition {
    base_builder(trigger_id)
        .condition(TriggerCondition::FixedInterval {
            interval_ms: INTERVAL_MS,
            timezone: TIMEZONE,
            schedule_anchor: Some(anchor),
            max_iterations: None,
        })
        .next_fire_at(Some(anchor))
        .build()
}

// ---------- Java ScheduledTimeSourceTest ----------

#[test]
fn once_definition_creates_one_occurrence_and_disables_schedule() {
    // Java: onceDefinitionCreatesOneOccurrenceAndDisablesSchedule
    let f = fixture(Duration::from_secs(1));
    let def = f
        .store
        .create_definition(&once_definition("once-1", at(300)))
        .expect("create definition");

    // 调度时刻之前：无到期项
    f.source.tick(now()).expect("tick");
    assert!(f
        .store
        .list_runs("once-1", 10)
        .expect("list runs")
        .is_empty());
    assert_eq!(f.source.last_next_fire_at(), Some(at(300)));

    // 到点：恰好一个 occurrence 被物化
    f.clock.set_instant(at(300));
    f.source.tick(at(300)).expect("tick");
    let runs = f.store.list_runs("once-1", 10).expect("list runs");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status(), TriggerRunStatus::Accepted);
    assert!(!runs[0].manual());
    assert_eq!(runs[0].scheduled_at(), &at(300));

    let reloaded = f
        .store
        .find_definition(def.trigger_id())
        .expect("find definition")
        .expect("present");
    assert!(!reloaded.enabled());
    assert_eq!(reloaded.next_fire_at(), None);
    assert_eq!(f.source.last_next_fire_at(), None);

    // 之后的 tick 无事可做：Once 调度已终结
    f.clock.set_instant(at(600));
    f.source.tick(at(600)).expect("tick");
    assert_eq!(f.store.list_runs("once-1", 10).expect("list runs").len(), 1);
}

#[test]
fn fixed_interval_advances_from_scheduled_time_not_completion_time() {
    // Java: fixedIntervalAdvancesFromScheduledTimeNotCompletionTime
    let f = fixture(Duration::from_secs(1));
    f.store
        .create_definition(&interval_definition("interval-1", now()))
        .expect("create definition");

    // 首个 occurrence 在锚点触发
    f.source.tick(now()).expect("tick");
    let first = &f.store.list_runs("interval-1", 10).expect("list runs")[0];
    assert_eq!(first.scheduled_at(), &now());

    // 下一个 occurrence 锚在调度轴（NOW+60）而非 tick 时刻：NOW+90 迟到
    // tick 仍产出 NOW+60 的 occurrence，不是 NOW+90。
    f.clock.set_instant(at(90));
    f.source.tick(at(90)).expect("tick");
    let runs = f.store.list_runs("interval-1", 10).expect("list runs");
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].scheduled_at(), &at(60));

    // 恰好推进一个 interval：下一个点落在轴上
    f.clock.set_instant(at(150));
    f.source.tick(at(150)).expect("tick");
    let reloaded = f
        .store
        .find_definition("interval-1")
        .expect("find definition")
        .expect("present");
    assert_eq!(reloaded.next_fire_at(), Some(&at(180)));
}

#[test]
fn overlapping_occurrence_is_skipped_via_unique_occurrence_key() {
    // Java: overlappingOccurrenceIsSkippedViaUniqueOccurrenceKey —— MVP 以
    // 唯一 occurrence key（triggerId#revision#scheduledAtMs）实现
    // OverlapPolicy.Skip：重物化同一 scheduled occurrence 是 no-op，
    // 调度照常推进。
    let f = fixture(Duration::from_secs(1));
    f.store
        .create_definition(&interval_definition("overlap-1", now()))
        .expect("create definition");

    f.source.tick(now()).expect("tick");
    assert_eq!(
        f.store.list_runs("overlap-1", 10).expect("list runs").len(),
        1
    );

    // 第二连接直写回拨 nextFireAt（不抬 revision——occurrence key 撞已有
    // 键），再于 NOW tick：唯一键使重复 run 不落库、nextFireAt 越过 NOW
    // 推进。
    reset_next_fire_at_directly(&f.db, "overlap-1", now().timestamp_millis());
    f.source.tick(now()).expect("tick");

    assert_eq!(
        f.store.list_runs("overlap-1", 10).expect("list runs").len(),
        1
    );
    let reloaded = f
        .store
        .find_definition("overlap-1")
        .expect("find definition")
        .expect("present");
    assert_ne!(reloaded.next_fire_at(), Some(&now()));
    assert!(reloaded.next_fire_at().is_some_and(|next| *next > now()));
}

#[test]
fn downtime_missed_once_is_compensated_once() {
    // Java: downtimeMissedOnceIsCompensatedOnce
    let f = fixture(Duration::from_secs(1));
    f.store
        .create_definition(&once_definition("once-down", at(300)))
        .expect("create definition");

    // 停机越过 runAt 之后恢复
    f.clock.set_instant(at(600));
    f.source.tick(at(600)).expect("tick");
    let first_recovery = f.store.list_runs("once-down", 10).expect("list runs");
    assert_eq!(first_recovery.len(), 1);
    assert_eq!(first_recovery[0].scheduled_at(), &at(300));

    // 停机后的第二次 tick 不得补出第二个 occurrence
    f.clock.set_instant(at(900));
    f.source.tick(at(900)).expect("tick");
    assert_eq!(
        f.store.list_runs("once-down", 10).expect("list runs").len(),
        1
    );
    assert!(!f
        .store
        .find_definition("once-down")
        .expect("find definition")
        .expect("present")
        .enabled());
}

#[test]
fn missed_historical_fixed_interval_occurrences_are_not_replayed() {
    // Java: missedHistoricalFixedIntervalOccurrencesAreNotReplayed ——
    // 60s 间隔、首 occurrence 于 NOW 到期；停机到 NOW+180，三个周期
    // （NOW / NOW+60 / NOW+120）流逝。
    let f = fixture(Duration::from_secs(1));
    f.store
        .create_definition(&interval_definition("interval-miss", now()))
        .expect("create definition");

    f.clock.set_instant(at(180));
    f.source.tick(at(180)).expect("tick");

    let runs = f.store.list_runs("interval-miss", 10).expect("list runs");
    // 只物化存储 nextFireAt=NOW 的那一个到期 occurrence；错过的历史
    // occurrence（NOW+60 / NOW+120）不补放，nextFireAt 跳到下一个未来点。
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].scheduled_at(), &now());

    let reloaded = f
        .store
        .find_definition("interval-miss")
        .expect("find definition")
        .expect("present");
    assert!(reloaded.next_fire_at().is_some_and(|next| *next > at(180)));

    // 同一时刻再 tick 无新增
    f.source.tick(at(180)).expect("tick");
    assert_eq!(
        f.store
            .list_runs("interval-miss", 10)
            .expect("list runs")
            .len(),
        1
    );
}

#[test]
fn run_now_does_not_change_definition_next_fire_at() {
    // Java: runNowDoesNotChangeDefinitionNextFireAt
    let f = fixture(Duration::from_secs(1));
    let def = f
        .store
        .create_definition(&interval_definition("manual-1", now()))
        .expect("create definition");
    assert_eq!(def.next_fire_at(), Some(&now()));

    let manual = f
        .store
        .create_manual_run(def.trigger_id(), "request-1")
        .expect("manual run");
    assert!(manual.manual());
    assert_eq!(manual.status(), TriggerRunStatus::Accepted);

    // 创建手动 run 不动调度
    assert_eq!(
        f.store
            .find_definition(def.trigger_id())
            .expect("find definition")
            .expect("present")
            .next_fire_at(),
        Some(&now())
    );

    // 调度 tick 独立于手动 run 照常推进
    f.source.tick(now()).expect("tick");
    let runs = f.store.list_runs(def.trigger_id(), 10).expect("list runs");
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().any(|run| run.manual()));
    assert!(runs.iter().any(|run| !run.manual()));
    assert_eq!(
        f.store
            .find_definition(def.trigger_id())
            .expect("find definition")
            .expect("present")
            .next_fire_at(),
        Some(&at(60))
    );
}

#[test]
fn notify_definition_changed_requeries_next_fire_at() {
    // Java: notifyDefinitionChangedRequeriesNextFireAt
    let f = fixture(Duration::from_secs(1));

    // 初始无调度
    assert_eq!(f.source.last_next_fire_at(), None);

    f.store
        .create_definition(&interval_definition("notify-1", at(120)))
        .expect("create definition");
    f.source.notify_definition_changed();
    assert_eq!(f.source.last_next_fire_at(), Some(at(120)));
}

// ---------- Rust 独有防线（D3 循环机器，Java 无对应用例） ----------

#[tokio::test]
async fn tokio_loop_materializes_due_occurrences_and_stops_cleanly() {
    let f = fixture(Duration::from_millis(50));
    f.store
        .create_definition(&interval_definition("loop-1", now()))
        .expect("create definition");

    f.source.start().expect("start");
    let mut materialized = false;
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        while f
            .store
            .list_runs("loop-1", 10)
            .expect("list runs")
            .is_empty()
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        materialized = true;
    })
    .await;
    assert!(materialized, "循环首个 tick 应物化到期 occurrence");

    f.source.stop();
    f.source.await_stop(Duration::from_secs(2)).await;
    // 循环退出后不再产出（时钟恒为 NOW，nextFireAt=NOW+60 永不到期）。
    assert_eq!(f.store.list_runs("loop-1", 10).expect("list runs").len(), 1);
}

#[tokio::test]
async fn notify_definition_changed_wakes_the_sleeping_loop() {
    // pollInterval 拉到 5s：若无唤醒打断，2s 截止内不可能出现物化。
    let f = fixture(Duration::from_secs(5));
    f.source.start().expect("start");
    // 让出一个窗口，确保循环已跑完首 tick（空库）并进入长 sleep
    //（current_thread runtime：任务在测试协程 yield 后才被调度）。
    tokio::time::sleep(Duration::from_millis(50)).await;

    f.store
        .create_definition(&interval_definition("wake-1", now()))
        .expect("create definition");
    f.source.notify_definition_changed();

    let mut materialized = false;
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        while f
            .store
            .list_runs("wake-1", 10)
            .expect("list runs")
            .is_empty()
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        materialized = true;
    })
    .await;
    assert!(materialized, "notify 应打断 5s 长 sleep 并立即物化");

    f.source.stop();
    f.source.await_stop(Duration::from_secs(2)).await;
}
