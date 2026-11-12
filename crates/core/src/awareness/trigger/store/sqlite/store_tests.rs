//! Store 级测试族（Java `SqliteTriggerStoreTest` /
//! `SqliteTriggerStoreMetadataTest` / `SqliteCalendarTest`）。
//!
//! Java 的 `@TempDir` 文件库 → 仓内惯例的手搓临时路径（`temp_db_path`，
//! 同 `store/default_stack_tests.rs`；无 `tempfile` 依赖，lite/testing.rs
//! 先例）；多数用例用 `Connection::open_in_memory()`。Java 测试在共享
//! JDBC 连接上直挂 `CREATE TRIGGER`——Rust 的 store 拥有连接，改在
//! 构造 store 前先 `schema::migrate` 建表再挂触发器（store 的迁移幂等，
//! 二次构造走空链）。
//!
//! Java 的 `Thread.sleep(2)` 制造 createdAt 差 → Rust 用显式 createdAt
//!（确定性，语义同为「按 createdAt 排序」）。

use chrono::{DateTime, TimeZone, Utc};
use chrono_tz::Tz;
use rusqlite::Connection;
use std::collections::HashMap;
use std::sync::Arc;

use crate::awareness::trigger::cycle::InMemoryDrivingCycleService;
use crate::awareness::trigger::model::{
    ActionPlanAction, ActionStep, AgentAction, ResourceRef, SignalExecutionStrategy,
    SignalOperator, TimeScope, ToolAction, TriggerAction, TriggerCondition, TriggerDefinition,
    TriggerDefinitionMetadata, TriggerRunStatus,
};
use crate::awareness::trigger::source::{Clock, FixedClock, SystemClock};
use crate::awareness::trigger::store::sqlite::codec::SqliteCodec;
use crate::awareness::trigger::store::sqlite::schema;
use crate::awareness::trigger::store::sqlite::SqliteTriggerStore;
use crate::awareness::trigger::store::TriggerStore;

const SHANGHAI: Tz = Tz::Asia__Shanghai;

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 8, 20, 10, 0, 0).unwrap()
}

fn instant(text: &str) -> DateTime<Utc> {
    text.parse().expect("valid instant")
}

fn fixed_clock() -> Arc<dyn Clock> {
    Arc::new(FixedClock::new(now()))
}

fn temp_db_path(tag: &str) -> String {
    let name = format!(
        "jiuwen-awareness-store-{tag}-{}.sqlite",
        uuid::Uuid::new_v4()
    );
    std::env::temp_dir()
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn base_builder(
    trigger_id: &str,
    name: &str,
) -> crate::awareness::trigger::model::TriggerDefinitionBuilder {
    let mut input = HashMap::new();
    input.insert(
        "reminder".to_owned(),
        serde_json::Value::String("water".into()),
    );
    TriggerDefinition::builder()
        .trigger_id(trigger_id)
        .owner_id("person-1")
        .device_id("car-1")
        .session_id("session-1")
        .interaction_id("interaction-1")
        .created_by("user-1")
        .delivery_key("person-1:car-1")
        .name(name)
        .action(TriggerAction::Agent(AgentAction::new(
            "future-act-agent",
            input,
        )))
        .enabled(true)
        .created_at(Some(now()))
        .updated_at(Some(now()))
}

fn interval_definition(next_fire_at: DateTime<Utc>) -> TriggerDefinition {
    base_builder("interval-trigger", "interval every 60s")
        .condition(TriggerCondition::FixedInterval {
            interval_ms: 60_000,
            timezone: SHANGHAI,
            schedule_anchor: Some(next_fire_at),
            max_iterations: None,
        })
        .next_fire_at(Some(next_fire_at))
        .build()
}

fn once_definition_at(run_at: DateTime<Utc>) -> TriggerDefinition {
    base_builder("once-trigger", "run once")
        .condition(TriggerCondition::Once {
            run_at,
            timezone: SHANGHAI,
        })
        .next_fire_at(Some(run_at))
        .build()
}

fn named_once_definition(trigger_id: &str, name: &str) -> TriggerDefinition {
    base_builder(trigger_id, name)
        .condition(TriggerCondition::Once {
            run_at: now(),
            timezone: SHANGHAI,
        })
        .next_fire_at(Some(now()))
        .build()
}

fn tool_action_definition(trigger_id: &str, action: TriggerAction) -> TriggerDefinition {
    base_builder(trigger_id, "tool action")
        .condition(TriggerCondition::Once {
            run_at: now(),
            timezone: SHANGHAI,
        })
        .next_fire_at(Some(now()))
        .action(action)
        .build()
}

fn new_fixed_store() -> SqliteTriggerStore {
    let conn = Connection::open_in_memory().expect("open in-memory db");
    SqliteTriggerStore::with_clock(conn, fixed_clock()).expect("open store")
}

fn new_system_store() -> SqliteTriggerStore {
    let conn = Connection::open_in_memory().expect("open in-memory db");
    SqliteTriggerStore::with_clock(conn, Arc::new(SystemClock)).expect("open store")
}

fn tables_and_indexes(path: &str) -> Vec<String> {
    let conn = Connection::open(path).expect("open db file");
    let mut stmt = conn
        .prepare("SELECT name FROM sqlite_master WHERE type IN ('table','index') AND name NOT LIKE 'sqlite_%'")
        .expect("prepare");
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .expect("query");
    rows.filter_map(|row| row.ok()).collect()
}

// ---------- SqliteTriggerStoreTest ----------

#[test]
fn migration_creates_versioned_tables_and_indexes() {
    // Java 断言含 trigger_schema_version 表——Rust 的版本载体是
    // PRAGMA user_version（design D5），以 schema_version() 断言替代。
    let db = temp_db_path("migration");
    let store =
        SqliteTriggerStore::with_clock(Connection::open(&db).expect("open db"), fixed_clock())
            .expect("open store");
    assert_eq!(store.schema_version().expect("schema version"), 2);

    let objects = tables_and_indexes(&db);
    for table in [
        "trigger_definitions",
        "trigger_events",
        "trigger_event_dedup",
        "trigger_runs",
        "trigger_delivery_events",
    ] {
        assert!(objects.iter().any(|o| o == table), "missing table {table}");
    }
    for index in [
        "idx_trigger_definitions_owner_device",
        "idx_trigger_definitions_enabled_next_fire",
        "idx_trigger_runs_trigger",
        "idx_trigger_runs_status_claimed",
        "uniq_trigger_runs_occurrence_key",
        "idx_trigger_delivery_events_owner_device_event",
    ] {
        assert!(objects.iter().any(|o| o == index), "missing index {index}");
    }
}

#[test]
fn create_run_uses_unique_occurrence_key() {
    let store = new_fixed_store();
    let definition = store
        .create_definition(&interval_definition(now()))
        .expect("create definition");

    let run = store
        .create_manual_run(definition.trigger_id(), "request-1")
        .expect("manual run");

    assert!(run.occurrence_key().contains("manual"));
    assert!(run.occurrence_key().contains("request-1"));
    assert_eq!(run.status(), TriggerRunStatus::Accepted);
    assert!(run.manual());

    let err = store
        .create_manual_run(definition.trigger_id(), "request-1")
        .expect_err("duplicate occurrence rejected");
    assert!(err.to_string().contains("occurrence"), "got: {err}");
}

#[test]
fn claim_accepted_run_is_conditional_and_only_one_worker_wins() {
    let store = new_fixed_store();
    let definition = store
        .create_definition(&interval_definition(now()))
        .expect("create definition");
    let due = store.claim_due_occurrences(now(), 10).expect("claim due");

    assert_eq!(due.len(), 1);
    assert_eq!(due[0].status(), TriggerRunStatus::Accepted);
    assert!(due[0].occurrence_key().contains(definition.trigger_id()));
    assert!(due[0].occurrence_key().contains('1'));

    let worker_one = store
        .claim_accepted_runs("worker-1", now() + chrono::Duration::seconds(60), 10)
        .expect("claim accepted");
    assert_eq!(worker_one.len(), 1);
    assert_eq!(worker_one[0].run_id(), due[0].run_id());
    assert_eq!(worker_one[0].status(), TriggerRunStatus::Claimed);
    assert_eq!(worker_one[0].worker_id(), Some("worker-1"));
    assert!(!worker_one[0].fencing_token().unwrap_or("").is_empty());

    let worker_two = store
        .claim_accepted_runs("worker-2", now() + chrono::Duration::seconds(60), 10)
        .expect("claim accepted");
    assert!(worker_two.is_empty());
}

#[test]
fn finish_requires_matching_run_state_and_fencing_token() {
    let store = new_fixed_store();
    store
        .create_definition(&interval_definition(now()))
        .expect("create definition");
    store.claim_due_occurrences(now(), 10).expect("claim due");
    let claimed = store
        .claim_accepted_runs("worker-1", now() + chrono::Duration::seconds(60), 10)
        .expect("claim accepted")
        .remove(0);

    let running = store
        .mark_running(claimed.run_id(), claimed.fencing_token().expect("token"))
        .expect("mark running");
    assert_eq!(running.status(), TriggerRunStatus::Running);

    let err = store
        .finish_succeeded(claimed.run_id(), "wrong-token", "ok")
        .expect_err("fencing mismatch rejected");
    assert!(err.to_string().contains("fencing"), "got: {err}");

    let done = store
        .finish_succeeded(
            claimed.run_id(),
            claimed.fencing_token().expect("token"),
            "ok",
        )
        .expect("finish");
    assert_eq!(done.status(), TriggerRunStatus::Succeeded);
    assert!(done.finished_at().is_some());

    assert!(store
        .finish_succeeded(
            claimed.run_id(),
            claimed.fencing_token().expect("token"),
            "ok"
        )
        .is_err());
}

#[test]
fn run_now_uses_independent_manual_occurrence_key() {
    let store = new_fixed_store();
    let definition = store
        .create_definition(&interval_definition(now()))
        .expect("create definition");

    let scheduled = store.claim_due_occurrences(now(), 10).expect("claim due");
    let manual = store
        .create_manual_run(definition.trigger_id(), "request-1")
        .expect("manual run");

    assert!(!scheduled[0].manual());
    assert!(manual.manual());
    assert_ne!(scheduled[0].occurrence_key(), manual.occurrence_key());
    assert!(scheduled[0]
        .occurrence_key()
        .contains(definition.trigger_id()));
    assert!(scheduled[0].occurrence_key().contains('1'));
    assert!(manual.occurrence_key().contains("manual"));
    assert!(manual.occurrence_key().contains("request-1"));
}

#[test]
fn claim_due_occurrences_atomically_advances_next_fire_at() {
    let store = new_fixed_store();
    let definition = store
        .create_definition(&interval_definition(now()))
        .expect("create definition");

    let first = store.claim_due_occurrences(now(), 10).expect("claim");
    let second = store.claim_due_occurrences(now(), 10).expect("claim");
    assert_eq!(first.len(), 1);
    assert!(second.is_empty());

    let third = store
        .claim_due_occurrences(now() + chrono::Duration::seconds(60), 10)
        .expect("claim");
    assert_eq!(third.len(), 1);
    assert_ne!(third[0].occurrence_key(), first[0].occurrence_key());

    let reloaded = store
        .find_definition(definition.trigger_id())
        .expect("find")
        .expect("present");
    assert_eq!(
        reloaded.next_fire_at(),
        Some(&(now() + chrono::Duration::seconds(120)))
    );
}

#[test]
fn once_definition_disables_after_single_occurrence() {
    let store = new_fixed_store();
    let definition = store
        .create_definition(&once_definition_at(now()))
        .expect("create definition");

    let first = store.claim_due_occurrences(now(), 10).expect("claim");
    let second = store
        .claim_due_occurrences(now() + chrono::Duration::seconds(60), 10)
        .expect("claim");
    assert_eq!(first.len(), 1);
    assert!(second.is_empty());

    let reloaded = store
        .find_definition(definition.trigger_id())
        .expect("find")
        .expect("present");
    assert!(!reloaded.enabled());
    assert_eq!(reloaded.next_fire_at(), None);
}

#[test]
fn schedule_retry_moves_to_retry_waiting_and_recovers() {
    let store = new_fixed_store();
    store
        .create_definition(&interval_definition(now()))
        .expect("create definition");
    store.claim_due_occurrences(now(), 10).expect("claim due");
    let claimed = store
        .claim_accepted_runs("worker-1", now() + chrono::Duration::seconds(60), 10)
        .expect("claim accepted")
        .remove(0);
    store
        .mark_running(claimed.run_id(), claimed.fencing_token().expect("token"))
        .expect("mark running");

    let retry = store
        .schedule_retry(
            claimed.run_id(),
            claimed.fencing_token().expect("token"),
            now() + chrono::Duration::seconds(30),
            "boom",
        )
        .expect("schedule retry");
    assert_eq!(retry.status(), TriggerRunStatus::RetryWaiting);
    assert_eq!(retry.attempt(), 2);
    assert_eq!(retry.error_message(), Some("boom"));

    let not_yet = store
        .claim_accepted_runs("worker-2", now() + chrono::Duration::seconds(60), 10)
        .expect("claim accepted");
    assert!(
        not_yet.is_empty(),
        "retry-waiting runs are not immediately claimable"
    );

    let recovered = store
        .recover_expired_runs(now() + chrono::Duration::seconds(30))
        .expect("recover");
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].status(), TriggerRunStatus::Accepted);

    let reclaimed = store
        .claim_accepted_runs("worker-2", now() + chrono::Duration::seconds(120), 10)
        .expect("claim accepted");
    assert_eq!(reclaimed.len(), 1);
    assert_eq!(reclaimed[0].worker_id(), Some("worker-2"));
}

#[test]
fn cancel_accepted_or_retrying_deterministically() {
    let store = new_fixed_store();
    store
        .create_definition(&interval_definition(now()))
        .expect("create definition");
    store.claim_due_occurrences(now(), 10).expect("claim due");

    let accepted = store
        .claim_accepted_runs("worker-1", now() + chrono::Duration::seconds(60), 10)
        .expect("claim accepted")
        .remove(0);
    store
        .mark_running(accepted.run_id(), accepted.fencing_token().expect("token"))
        .expect("mark running");
    let retry = store
        .schedule_retry(
            accepted.run_id(),
            accepted.fencing_token().expect("token"),
            now() + chrono::Duration::seconds(30),
            "fail",
        )
        .expect("schedule retry");

    let canceled = store
        .cancel_accepted_or_retrying(retry.run_id())
        .expect("cancel");
    assert_eq!(canceled.status(), TriggerRunStatus::Canceled);

    assert!(store.cancel_accepted_or_retrying(retry.run_id()).is_err());
}

#[test]
fn update_definition_enforces_optimistic_revision() {
    let store = new_fixed_store();
    let definition = store
        .create_definition(&interval_definition(now()))
        .expect("create definition");

    let renamed = TriggerDefinition::builder()
        .trigger_id(definition.trigger_id())
        .owner_id(definition.owner_id())
        .device_id(definition.device_id())
        .delivery_key(definition.delivery_key())
        .name("renamed")
        .condition(TriggerCondition::FixedInterval {
            interval_ms: 60_000,
            timezone: SHANGHAI,
            schedule_anchor: Some(now()),
            max_iterations: None,
        })
        .action(definition.action().clone())
        .next_fire_at(Some(now()))
        .created_at(definition.created_at().copied())
        .build();
    let updated = store.update_definition(1, &renamed).expect("update");
    assert_eq!(updated.revision(), 2);
    assert_eq!(updated.name(), "renamed");

    let err = store
        .update_definition(1, &renamed)
        .expect_err("stale revision");
    assert!(err.to_string().contains("revision"), "got: {err}");
}

#[test]
fn append_delivery_event_reads_back_in_order() {
    let store = new_fixed_store();
    let definition = store
        .create_definition(&interval_definition(now()))
        .expect("create definition");
    let run = store
        .create_manual_run(definition.trigger_id(), "delivery-request")
        .expect("manual run");
    let first = store
        .append_delivery_event(
            definition.owner_id(),
            definition.device_id(),
            definition.trigger_id(),
            run.run_id(),
            "RUN_STARTED",
            "",
            now(),
        )
        .expect("append");
    let second = store
        .append_delivery_event(
            definition.owner_id(),
            definition.device_id(),
            definition.trigger_id(),
            run.run_id(),
            "RUN_SUCCEEDED",
            "{\"ok\":true}",
            now() + chrono::Duration::seconds(1),
        )
        .expect("append");

    assert!(first.event_id() > 0);
    assert!(second.event_id() > first.event_id());

    let all = store
        .read_delivery_events_after(definition.owner_id(), definition.device_id(), 0, 10)
        .expect("read");
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].event_id(), first.event_id());
    assert_eq!(all[1].type_(), "RUN_SUCCEEDED");
    assert_eq!(all[1].payload(), "{\"ok\":true}");

    let tail = store
        .read_delivery_events_after(
            definition.owner_id(),
            definition.device_id(),
            first.event_id(),
            10,
        )
        .expect("read");
    assert_eq!(tail.len(), 1);
    assert_eq!(tail[0].event_id(), second.event_id());
}

#[test]
fn append_delivery_event_rejects_missing_trigger_or_run_without_creating_rows() {
    let store = new_fixed_store();
    assert!(store
        .append_delivery_event(
            "owner-1",
            "car-1",
            "missing-trigger",
            "missing-run",
            "RUN_STARTED",
            "",
            now()
        )
        .is_err());
    assert!(store
        .read_delivery_events_after("owner-1", "car-1", 0, 10)
        .expect("read")
        .is_empty());

    let definition = store
        .create_definition(&interval_definition(now()))
        .expect("create definition");
    assert!(store
        .append_delivery_event(
            definition.owner_id(),
            definition.device_id(),
            definition.trigger_id(),
            "missing-run",
            "RUN_STARTED",
            "",
            now(),
        )
        .is_err());
    assert!(store
        .read_delivery_events_after(definition.owner_id(), definition.device_id(), 0, 10)
        .expect("read")
        .is_empty());

    let run = store
        .create_manual_run(definition.trigger_id(), "deleted-delivery-request")
        .expect("manual run");
    store
        .delete_definition(definition.trigger_id(), definition.revision())
        .expect("delete");
    assert!(store
        .append_delivery_event(
            definition.owner_id(),
            definition.device_id(),
            definition.trigger_id(),
            run.run_id(),
            "RUN_FINISHED",
            "",
            now(),
        )
        .is_err());
    assert!(store
        .read_delivery_events_after(definition.owner_id(), definition.device_id(), 0, 10)
        .expect("read")
        .is_empty());
}

#[test]
fn delete_definition_physically_removes_definition_runs_and_delivery_events() {
    let store = new_fixed_store();
    let definition = store
        .create_definition(&interval_definition(now()))
        .expect("create definition");
    let run = store
        .create_manual_run(definition.trigger_id(), "delete-request")
        .expect("manual run");
    store
        .append_delivery_event(
            definition.owner_id(),
            definition.device_id(),
            definition.trigger_id(),
            run.run_id(),
            "RUN_ACCEPTED",
            "",
            now(),
        )
        .expect("append");

    store
        .delete_definition(definition.trigger_id(), definition.revision())
        .expect("delete");

    assert_eq!(
        store
            .find_definition(definition.trigger_id())
            .expect("find"),
        None
    );
    assert!(store
        .list_definitions(definition.owner_id(), definition.device_id())
        .expect("list")
        .is_empty());
    assert!(store
        .list_runs(definition.trigger_id(), 10)
        .expect("list")
        .is_empty());
    assert_eq!(store.find_run(run.run_id()).expect("find"), None);
    assert!(store
        .read_delivery_events_after(definition.owner_id(), definition.device_id(), 0, 10)
        .expect("read")
        .is_empty());
}

#[test]
fn delete_definition_wrong_revision_does_not_delete_anything() {
    let store = new_fixed_store();
    let definition = store
        .create_definition(&interval_definition(now()))
        .expect("create definition");
    let run = store
        .create_manual_run(definition.trigger_id(), "delete-request")
        .expect("manual run");
    let event = store
        .append_delivery_event(
            definition.owner_id(),
            definition.device_id(),
            definition.trigger_id(),
            run.run_id(),
            "RUN_ACCEPTED",
            "",
            now(),
        )
        .expect("append");

    let err = store
        .delete_definition(definition.trigger_id(), definition.revision() + 1)
        .expect_err("revision mismatch rejected");
    assert!(err.to_string().contains("revision"), "got: {err}");

    assert!(store
        .find_definition(definition.trigger_id())
        .expect("find")
        .is_some());
    assert!(store.find_run(run.run_id()).expect("find").is_some());
    let events = store
        .read_delivery_events_after(definition.owner_id(), definition.device_id(), 0, 10)
        .expect("read");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_id(), event.event_id());
}

#[test]
fn delete_definition_rolls_back_when_run_deletion_fails() {
    // Java 在共享连接上直挂 ABORT 触发器；Rust 先 migrate 建表、挂触发器、
    // 再构造 store（其迁移幂等）。
    let db = temp_db_path("delete-rollback");
    let conn = Connection::open(&db).expect("open db");
    schema::migrate(&conn).expect("migrate");
    conn.execute_batch(
        "CREATE TRIGGER fail_trigger_run_delete BEFORE DELETE ON trigger_runs \
         BEGIN SELECT RAISE(ABORT, 'forced delete failure'); END",
    )
    .expect("create abort trigger");
    let store = SqliteTriggerStore::with_clock(conn, fixed_clock()).expect("open store");

    let definition = store
        .create_definition(&interval_definition(now()))
        .expect("create definition");
    let run = store
        .create_manual_run(definition.trigger_id(), "delete-request")
        .expect("manual run");
    let event = store
        .append_delivery_event(
            definition.owner_id(),
            definition.device_id(),
            definition.trigger_id(),
            run.run_id(),
            "RUN_ACCEPTED",
            "",
            now(),
        )
        .expect("append");

    let err = store
        .delete_definition(definition.trigger_id(), definition.revision())
        .expect_err("forced failure");
    assert!(err.to_string().contains("delete"), "got: {err}");

    assert!(store
        .find_definition(definition.trigger_id())
        .expect("find")
        .is_some());
    assert!(store.find_run(run.run_id()).expect("find").is_some());
    let events = store
        .read_delivery_events_after(definition.owner_id(), definition.device_id(), 0, 10)
        .expect("read");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_id(), event.event_id());
}

#[test]
fn tool_action_and_resource_ref_round_trips_exactly() {
    let store = new_fixed_store();
    // Resolved 分支：ResourceRef 在、approvedTarget 缺省。
    let mut tags = HashMap::new();
    tags.insert("region".to_owned(), "cn".to_owned());
    let resource = ResourceRef::new("local-general-mcp", "echo", Some("1".into()), tags)
        .expect("valid resource");
    let mut arguments = HashMap::new();
    arguments.insert(
        "message".to_owned(),
        serde_json::Value::String("hello".into()),
    );
    let resolved = ToolAction::new(Some(resource), None, arguments);
    let resolved_def = store
        .create_definition(&tool_action_definition(
            "tool-resolved",
            TriggerAction::Tool(resolved),
        ))
        .expect("create");

    let reloaded = store
        .find_definition(resolved_def.trigger_id())
        .expect("find")
        .expect("present");
    let TriggerAction::Tool(resolved_tool) = reloaded.action() else {
        panic!("not tool");
    };
    assert_eq!(resolved_tool.approved_target(), None);
    assert_eq!(
        resolved_tool.arguments().get("message"),
        Some(&serde_json::Value::String("hello".into()))
    );
    let resource = resolved_tool.resource().expect("resource");
    assert_eq!(resource.server_id(), "local-general-mcp");
    assert_eq!(resource.name(), "echo");
    assert_eq!(resource.version(), Some("1"));
    assert_eq!(resource.tags().get("region"), Some(&"cn".to_owned()));

    // Approved 分支：resource 缺省、approvedTarget 在。
    let mut kv = HashMap::new();
    kv.insert("k".to_owned(), serde_json::Value::String("v".into()));
    let approved = ToolAction::approved("echo", kv);
    let approved_def = store
        .create_definition(&tool_action_definition(
            "tool-approved",
            TriggerAction::Tool(approved),
        ))
        .expect("create");

    let reloaded = store
        .find_definition(approved_def.trigger_id())
        .expect("find")
        .expect("present");
    let TriggerAction::Tool(approved_tool) = reloaded.action() else {
        panic!("not tool");
    };
    assert!(approved_tool.resource().is_none());
    assert_eq!(approved_tool.approved_target(), Some("echo"));
    assert_eq!(
        approved_tool.arguments().get("k"),
        Some(&serde_json::Value::String("v".into()))
    );
}

#[test]
fn list_definitions_uses_trigger_id_as_stable_secondary_order_for_equal_created_at() {
    let store = new_fixed_store();
    store
        .create_definition(&named_once_definition("trigger-a", "a"))
        .expect("create");
    store
        .create_definition(&named_once_definition("trigger-c", "c"))
        .expect("create");
    store
        .create_definition(&named_once_definition("trigger-b", "b"))
        .expect("create");

    let definitions = store.list_definitions("person-1", "car-1").expect("list");
    let ids: Vec<&str> = definitions.iter().map(|def| def.trigger_id()).collect();
    assert_eq!(ids, vec!["trigger-c", "trigger-b", "trigger-a"]);
}

// ---------- SqliteTriggerStoreMetadataTest ----------

fn definition_with_metadata(
    trigger_id: &str,
    meta: TriggerDefinitionMetadata,
) -> TriggerDefinition {
    let condition = TriggerCondition::all_of(vec![TriggerCondition::signal_threshold(
        "car://Temp",
        SignalOperator::Gt,
        35.0,
        None,
        SignalExecutionStrategy::Edge,
        None,
    )
    .expect("valid signal")])
    .expect("valid all-of");
    let mut switch = HashMap::new();
    switch.insert("switch".to_owned(), serde_json::Value::String("On".into()));
    let action = ActionPlanAction::new(vec![
        ActionStep::new("set_hvac_power", switch).expect("step")
    ])
    .expect("valid plan");
    TriggerDefinition::builder()
        .trigger_id(trigger_id)
        .owner_id("owner-1")
        .device_id("device-1")
        .condition(condition)
        .action(TriggerAction::ActionPlan(action))
        .metadata(Some(meta))
        .created_at(Some(instant("2026-09-08T00:00:00Z")))
        .updated_at(Some(instant("2026-09-08T00:00:00Z")))
        .build()
}

#[test]
fn schema_version_is_2_after_migration() {
    let store = new_system_store();
    assert_eq!(store.schema_version().expect("schema version"), 2);
}

#[test]
fn create_and_find_with_metadata() {
    let store = new_system_store();
    let meta = TriggerDefinitionMetadata::new(
        Some("high-temp-cooling-auto".into()),
        Some("cand-1".into()),
        Some("high-temp-cooling-auto:cand-1".into()),
    )
    .expect("valid metadata");
    let def = definition_with_metadata("t-1", meta);
    store.create_definition(&def).expect("create");

    let found = store
        .find_definition("t-1")
        .expect("find")
        .expect("present");
    assert_eq!(
        found.metadata().automation_key(),
        Some("high-temp-cooling-auto")
    );
    assert_eq!(found.metadata().candidate_id(), Some("cand-1"));
    assert_eq!(
        found.metadata().idempotency_key(),
        Some("high-temp-cooling-auto:cand-1")
    );
}

#[test]
fn create_without_metadata_defaults_to_empty() {
    let store = new_system_store();
    let def = definition_with_metadata("t-1", TriggerDefinitionMetadata::empty());
    store.create_definition(&def).expect("create");

    let found = store
        .find_definition("t-1")
        .expect("find")
        .expect("present");
    assert_eq!(*found.metadata(), TriggerDefinitionMetadata::empty());
}

#[test]
fn update_preserves_metadata() {
    let store = new_system_store();
    let meta = TriggerDefinitionMetadata::new(
        Some("high-temp-cooling-auto".into()),
        Some("cand-1".into()),
        Some("key-1".into()),
    )
    .expect("valid metadata");
    let def = definition_with_metadata("t-1", meta.clone());
    store.create_definition(&def).expect("create");

    let updated = def.with_revision(2, instant("2026-09-08T01:00:00Z"));
    store.update_definition(1, &updated).expect("update");

    let found = store
        .find_definition("t-1")
        .expect("find")
        .expect("present");
    assert_eq!(*found.metadata(), meta);
    assert_eq!(found.revision(), 2);
}

#[test]
fn partial_unique_index_prevents_two_enabled_same_automation_key() {
    let store = new_system_store();
    let meta = TriggerDefinitionMetadata::new(
        Some("high-temp-cooling-auto".into()),
        Some("cand-1".into()),
        Some("key-1".into()),
    )
    .expect("valid metadata");
    store
        .create_definition(&definition_with_metadata("t-1", meta))
        .expect("create");

    let meta2 = TriggerDefinitionMetadata::new(
        Some("high-temp-cooling-auto".into()),
        Some("cand-2".into()),
        Some("key-2".into()),
    )
    .expect("valid metadata");
    assert!(store
        .create_definition(&definition_with_metadata("t-2", meta2))
        .is_err());
}

#[test]
fn allows_disabled_and_enabled_same_automation_key() {
    let store = new_system_store();
    let meta = TriggerDefinitionMetadata::new(
        Some("high-temp-cooling-auto".into()),
        Some("cand-1".into()),
        Some("key-1".into()),
    )
    .expect("valid metadata");
    let def1 = definition_with_metadata("t-1", meta);
    let created = store.create_definition(&def1).expect("create");

    // 禁用 def1。
    let disabled = created.with_enabled(false, Utc::now());
    store.update_definition(1, &disabled).expect("disable");

    // 同 automationKey 的 enabled def2 现在可建。
    let meta2 = TriggerDefinitionMetadata::new(
        Some("high-temp-cooling-auto".into()),
        Some("cand-2".into()),
        Some("key-2".into()),
    )
    .expect("valid metadata");
    store
        .create_definition(&definition_with_metadata("t-2", meta2))
        .expect("create");
    assert!(store.find_definition("t-2").expect("find").is_some());
}

#[test]
fn idempotency_key_unique_prevents_duplicate() {
    let store = new_system_store();
    let meta = TriggerDefinitionMetadata::new(
        Some("high-temp-cooling-auto".into()),
        Some("cand-1".into()),
        Some("same-key".into()),
    )
    .expect("valid metadata");
    store
        .create_definition(&definition_with_metadata("t-1", meta.clone()))
        .expect("create");

    assert!(store
        .create_definition(&definition_with_metadata("t-2", meta))
        .is_err());
}

#[test]
fn action_plan_action_round_trips_through_store() {
    let store = new_system_store();
    let mut switch = HashMap::new();
    switch.insert("switch".to_owned(), serde_json::Value::String("On".into()));
    let s1 = ActionStep::new("set_hvac_power", switch).expect("step");
    let mut args2 = HashMap::new();
    args2.insert(
        "function".to_owned(),
        serde_json::Value::String("set".into()),
    );
    args2.insert("temperature".to_owned(), serde_json::Value::from(22));
    args2.insert(
        "position".to_owned(),
        serde_json::json!(["MainDrive", "Co-pilot"]),
    );
    let s2 = ActionStep::new("set_hvac_temperature", args2).expect("step");
    let plan = ActionPlanAction::new(vec![s1, s2]).expect("plan");

    let condition = TriggerCondition::all_of(vec![TriggerCondition::signal_threshold(
        "car://Temp",
        SignalOperator::Gt,
        35.0,
        None,
        SignalExecutionStrategy::Edge,
        None,
    )
    .expect("signal")])
    .expect("all-of");
    let def = TriggerDefinition::builder()
        .trigger_id("t-plan-1")
        .owner_id("o-1")
        .device_id("d-1")
        .condition(condition)
        .action(TriggerAction::ActionPlan(plan))
        .created_at(Some(Utc::now()))
        .updated_at(Some(Utc::now()))
        .build();
    store.create_definition(&def).expect("create");

    let found = store
        .find_definition("t-plan-1")
        .expect("find")
        .expect("present");
    let TriggerAction::ActionPlan(back) = found.action() else {
        panic!("not action plan");
    };
    assert_eq!(back.steps().len(), 2);
    assert_eq!(
        back.steps()[1].arguments().get("temperature"),
        Some(&serde_json::Value::from(22))
    );
}

#[test]
fn any_of_condition_round_trips_through_store() {
    let store = new_system_store();
    let rain = TriggerCondition::signal_threshold(
        "car://Weather",
        SignalOperator::Eq,
        1.0,
        None,
        SignalExecutionStrategy::Edge,
        None,
    )
    .expect("signal");
    let win1 = TriggerCondition::signal_threshold(
        "car://Win1",
        SignalOperator::Gt,
        0.0,
        None,
        SignalExecutionStrategy::Edge,
        None,
    )
    .expect("signal");
    let win2 = TriggerCondition::signal_threshold(
        "car://Win2",
        SignalOperator::Gt,
        0.0,
        None,
        SignalExecutionStrategy::Edge,
        None,
    )
    .expect("signal");
    let any_of = TriggerCondition::any_of(vec![win1, win2]).expect("any-of");
    let all_of = TriggerCondition::all_of(vec![rain, any_of]).expect("all-of");

    let mut no_args = HashMap::new();
    no_args.insert("none".to_owned(), serde_json::Value::String("".into()));
    let action = ActionPlanAction::new(vec![
        ActionStep::new("close_windows", no_args).expect("step")
    ])
    .expect("plan");
    let def = TriggerDefinition::builder()
        .trigger_id("t-rain-1")
        .owner_id("o-1")
        .device_id("d-1")
        .condition(all_of)
        .action(TriggerAction::ActionPlan(action))
        .created_at(Some(Utc::now()))
        .updated_at(Some(Utc::now()))
        .build();
    store.create_definition(&def).expect("create");

    let found = store
        .find_definition("t-rain-1")
        .expect("find")
        .expect("present");
    let TriggerCondition::AllOf { conditions, .. } = found.condition() else {
        panic!("not all-of");
    };
    assert_eq!(conditions.len(), 2);
    assert!(matches!(conditions[1], TriggerCondition::AnyOf { .. }));
}

#[test]
fn v1_database_auto_migrates_to_v2() {
    // Java 版本载体是 trigger_schema_version 表；Rust 是 PRAGMA user_version
    //（design D5）。v1 库用生产 v1 迁移链语句构造（真实 v1 形状：五表
    // 全有、无 v2 列）+ user_version=1。
    let db = temp_db_path("v1-migration");
    let conn = Connection::open(&db).expect("open db");
    for statement in schema::V1_STATEMENTS {
        conn.execute_batch(statement).expect("build v1 schema");
    }
    conn.execute_batch("PRAGMA user_version = 1;")
        .expect("stamp v1");

    // 行内 JSON 经 codec 生成，形状与 store 读回一致。
    let all_of = TriggerCondition::all_of(vec![TriggerCondition::signal_threshold(
        "car://Temp",
        SignalOperator::Gt,
        35.0,
        None,
        SignalExecutionStrategy::Edge,
        None,
    )
    .expect("signal")])
    .expect("all-of");
    let mut switch = HashMap::new();
    switch.insert("switch".to_owned(), serde_json::Value::String("On".into()));
    let action =
        ActionPlanAction::new(vec![ActionStep::new("noop", HashMap::new()).expect("step")])
            .expect("plan");
    let condition_data = SqliteCodec::encode_condition(&all_of).expect("encode");
    let action_data =
        SqliteCodec::encode_action(&TriggerAction::ActionPlan(action)).expect("encode");
    conn.execute(
        "INSERT INTO trigger_definitions(trigger_id, owner_id, device_id, condition_data, \
         action_data, revision, enabled, created_at_ms, updated_at_ms) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        rusqlite::params![
            "v1-trigger",
            "owner-1",
            "device-1",
            condition_data,
            action_data,
            1_i64,
            1_i64,
            0_i64,
            0_i64
        ],
    )
    .expect("insert v1 row");

    // 同一文件上以 v2 代码打开。
    let store = SqliteTriggerStore::with_clock(conn, Arc::new(SystemClock)).expect("open store");
    assert_eq!(store.schema_version().expect("schema version"), 2);

    // 三个 metadata 列已存在（PRAGMA table_info）。
    let mut columns = Vec::new();
    {
        let guard = store.lock();
        let mut stmt = guard
            .connection
            .prepare("PRAGMA table_info(trigger_definitions)")
            .expect("prepare");
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .expect("query");
        for column in rows {
            columns.push(column.expect("column"));
        }
    }
    for column in ["automation_key", "candidate_id", "idempotency_key"] {
        assert!(
            columns.iter().any(|c| c == column),
            "missing column {column}"
        );
    }

    // 三个 v2 索引存在（Java 测试把 automation_key 索引误写成 idx_ 前缀
    //——DDL 实际是 uniq_ 前缀；此处按 DDL 真名断言，不带 LIKE 过滤）。
    let mut indexes = Vec::new();
    {
        let guard = store.lock();
        let mut stmt = guard
            .connection
            .prepare("SELECT name FROM sqlite_master WHERE type='index'")
            .expect("prepare");
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .expect("query");
        for index in rows {
            indexes.push(index.expect("index"));
        }
    }
    for index in [
        "uniq_trigger_definitions_automation_key_enabled",
        "idx_trigger_definitions_idempotency_key",
        "idx_trigger_definitions_candidate_id",
    ] {
        assert!(indexes.iter().any(|i| i == index), "missing index {index}");
    }

    // v1 行以空 metadata round-trip。
    let found = store
        .find_definition("v1-trigger")
        .expect("find")
        .expect("present");
    assert_eq!(*found.metadata(), TriggerDefinitionMetadata::empty());
    assert!(matches!(found.action(), TriggerAction::ActionPlan(_)));
}

// ---------- SqliteCalendarTest ----------

const UTC_TZ: Tz = Tz::Etc__UTC;

fn calendar_definition(
    trigger_id: &str,
    schedule: crate::awareness::trigger::model::CalendarSchedule,
    next_fire_at: DateTime<Utc>,
) -> TriggerDefinition {
    TriggerDefinition::builder()
        .trigger_id(trigger_id)
        .owner_id("owner")
        .device_id("device")
        .condition(TriggerCondition::Calendar { schedule })
        .action(TriggerAction::Agent(AgentAction::new(
            "agent",
            HashMap::new(),
        )))
        .next_fire_at(Some(next_fire_at))
        .build()
}

#[test]
fn codec_round_trips_calendar_with_stable_discriminator_and_fields() {
    // Java "type":"DAILY" 字节稳定断言 → 新格式（D5）：kind/cadence 双 tag。
    let daily = TriggerCondition::Calendar {
        schedule: crate::awareness::trigger::model::CalendarSchedule::Daily {
            local_time: chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
            timezone: UTC_TZ,
        },
    };
    let json = SqliteCodec::encode_condition(&daily).expect("encode");
    assert_eq!(
        json,
        r#"{"kind":"calendar","schedule":{"cadence":"daily","localTime":"09:30:00","timezone":"Etc/UTC"}}"#
    );
    assert_eq!(SqliteCodec::decode_condition(&json).expect("decode"), daily);
}

#[test]
fn codec_exactly_round_trips_weekly_monthly_and_yearly_calendar_schedules() {
    let nine_thirty = chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap();
    let weekly = TriggerCondition::Calendar {
        schedule: crate::awareness::trigger::model::CalendarSchedule::new_weekly(
            std::collections::HashSet::from([chrono::Weekday::Wed, chrono::Weekday::Mon]),
            nine_thirty,
            SHANGHAI,
        )
        .expect("valid weekly"),
    };
    let monthly = TriggerCondition::Calendar {
        schedule: crate::awareness::trigger::model::CalendarSchedule::new_monthly(
            31,
            nine_thirty,
            SHANGHAI,
        )
        .expect("valid monthly"),
    };
    let yearly = TriggerCondition::Calendar {
        schedule: crate::awareness::trigger::model::CalendarSchedule::new_yearly(
            chrono::Month::February,
            29,
            nine_thirty,
            SHANGHAI,
        )
        .expect("valid yearly"),
    };

    // Weekly 的 days 是 HashSet（Java 排序列表），序列化顺序不定 → 不做
    // 字节稳定断言，改断言往返等值 + 变体名/星期名在场（chrono 的
    // Weekday wire 名是 Mon/Wed，D5 新格式）。
    let weekly_json = SqliteCodec::encode_condition(&weekly).expect("encode");
    assert!(weekly_json.contains(r#""cadence":"weekly""#));
    assert!(weekly_json.contains("Mon"));
    assert!(weekly_json.contains("Wed"));
    assert_eq!(
        SqliteCodec::decode_condition(&weekly_json).expect("decode"),
        weekly
    );

    let monthly_json = SqliteCodec::encode_condition(&monthly).expect("encode");
    assert_eq!(
        monthly_json,
        r#"{"kind":"calendar","schedule":{"cadence":"monthly","dayOfMonth":31,"localTime":"09:30:00","timezone":"Asia/Shanghai"}}"#
    );
    assert_eq!(
        SqliteCodec::decode_condition(&monthly_json).expect("decode"),
        monthly
    );

    let yearly_json = SqliteCodec::encode_condition(&yearly).expect("encode");
    assert_eq!(
        yearly_json,
        r#"{"kind":"calendar","schedule":{"cadence":"yearly","month":"February","dayOfMonth":29,"localTime":"09:30:00","timezone":"Asia/Shanghai"}}"#
    );
    assert_eq!(
        SqliteCodec::decode_condition(&yearly_json).expect("decode"),
        yearly
    );
}

#[test]
fn codec_rejects_malformed_calendar_payloads_using_the_existing_decode_convention() {
    // Java: 非法 JSON → IllegalStateException "failed to decode trigger value"。
    let err = SqliteCodec::decode_condition("{not-json}").expect_err("malformed");
    assert!(
        err.to_string().contains("failed to decode trigger value"),
        "got: {err}"
    );

    // Java: 带秒的 HH:mm 精度拒绝（"09:30:00"）——新格式下 serde 解析
    // "09:30:00" 得到秒为零的 NaiveTime（值上就是分钟精度，被接受——
    // 字符串级拒绝是 Java 手拼解析器的产物，值级校验使其失去意义）；
    // 分钟精度校验对**非零秒**的值生效，消息为 "time must have minute
    // precision"（与 Java 的 "HH:mm" 形状不同，在此标注）。
    let malformed = r#"{"kind":"calendar","schedule":{"cadence":"daily","localTime":"09:30:05","timezone":"Etc/UTC"}}"#;
    let err = SqliteCodec::decode_condition(malformed).expect_err("sub-minute");
    assert!(err.to_string().contains("minute precision"), "got: {err}");
}

fn fixed_calendar_store() -> SqliteTriggerStore {
    // Java CalendarTest 用 Clock.fixed(2026-08-20T08:00:00Z)。
    let conn = Connection::open_in_memory().expect("open in-memory db");
    let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(instant("2026-08-20T08:00:00Z")));
    SqliteTriggerStore::with_clock(conn, clock).expect("open store")
}

#[test]
fn calendar_due_materialization_uses_calendar_key_and_advances_atomically() {
    let store = fixed_calendar_store();
    let first_at = instant("2026-08-20T09:30:00Z");
    let definition = store
        .create_definition(&calendar_definition(
            "calendar-trigger",
            crate::awareness::trigger::model::CalendarSchedule::Daily {
                local_time: chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
                timezone: UTC_TZ,
            },
            first_at,
        ))
        .expect("create");

    let runs = store.claim_due_occurrences(first_at, 10).expect("claim");

    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].occurrence_key(),
        format!(
            "calendar:calendar-trigger:1:{}",
            first_at.timestamp_millis()
        )
    );
    assert!(store
        .claim_due_occurrences(first_at, 10)
        .expect("claim")
        .is_empty());
    assert_eq!(
        store
            .find_definition(definition.trigger_id())
            .expect("find")
            .expect("present")
            .next_fire_at(),
        Some(&instant("2026-08-21T09:30:00Z"))
    );
}

#[test]
fn weekly_due_materialization_uses_the_scheduled_weekday_and_advances_to_the_next_one() {
    let store = fixed_calendar_store();
    let first_at = instant("2026-08-24T09:30:00Z");
    let definition = store
        .create_definition(&calendar_definition(
            "weekly-trigger",
            crate::awareness::trigger::model::CalendarSchedule::new_weekly(
                std::collections::HashSet::from([chrono::Weekday::Mon]),
                chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
                UTC_TZ,
            )
            .expect("valid weekly"),
            first_at,
        ))
        .expect("create");

    let runs = store.claim_due_occurrences(first_at, 10).expect("claim");

    assert_eq!(runs.len(), 1);
    assert_eq!(
        runs[0].occurrence_key(),
        format!("calendar:weekly-trigger:1:{}", first_at.timestamp_millis())
    );
    assert_eq!(
        store
            .find_definition(definition.trigger_id())
            .expect("find")
            .expect("present")
            .next_fire_at(),
        Some(&instant("2026-08-31T09:30:00Z"))
    );
}

#[test]
fn late_calendar_claim_creates_only_current_due_occurrence_and_skips_missed_occurrences() {
    let store = fixed_calendar_store();
    let first_at = instant("2026-08-17T09:30:00Z");
    let definition = store
        .create_definition(&calendar_definition(
            "late-trigger",
            crate::awareness::trigger::model::CalendarSchedule::Daily {
                local_time: chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
                timezone: UTC_TZ,
            },
            first_at,
        ))
        .expect("create");

    let runs = store
        .claim_due_occurrences(instant("2026-08-20T12:00:00Z"), 10)
        .expect("claim");

    assert_eq!(runs.len(), 1);
    assert_eq!(*runs[0].scheduled_at(), first_at);
    assert_eq!(
        store
            .find_definition(definition.trigger_id())
            .expect("find")
            .expect("present")
            .next_fire_at(),
        Some(&instant("2026-08-21T09:30:00Z"))
    );
}

#[test]
fn spring_forward_calendar_claim_skips_gap_and_advances_to_valid_occurrence() {
    // DST gap 语义（design §4-1：照 Java 现状平移并标注）。
    let store = fixed_calendar_store();
    let first_at = instant("2026-03-07T07:30:00Z");
    let definition = store
        .create_definition(&calendar_definition(
            "dst-trigger",
            crate::awareness::trigger::model::CalendarSchedule::Daily {
                local_time: chrono::NaiveTime::from_hms_opt(2, 30, 0).unwrap(),
                timezone: Tz::America__New_York,
            },
            first_at,
        ))
        .expect("create");

    let runs = store
        .claim_due_occurrences(instant("2026-03-07T12:00:00Z"), 10)
        .expect("claim");

    assert_eq!(runs.len(), 1);
    assert_eq!(*runs[0].scheduled_at(), first_at);
    assert_eq!(
        store
            .find_definition(definition.trigger_id())
            .expect("find")
            .expect("present")
            .next_fire_at(),
        Some(&instant("2026-03-09T06:30:00Z"))
    );
}

#[test]
fn stale_calendar_advance_rolls_back_its_materialized_run() {
    // Java 在共享连接挂 RAISE(IGNORE) 触发器；先 migrate 建表再挂。
    let db = temp_db_path("stale-calendar");
    let conn = Connection::open(&db).expect("open db");
    schema::migrate(&conn).expect("migrate");
    conn.execute_batch(
        "CREATE TRIGGER reject_calendar_advance BEFORE UPDATE ON trigger_definitions \
         WHEN OLD.trigger_id = 'stale-trigger' BEGIN SELECT RAISE(IGNORE); END",
    )
    .expect("create ignore trigger");
    let clock: Arc<dyn Clock> = Arc::new(FixedClock::new(instant("2026-08-20T08:00:00Z")));
    let store = SqliteTriggerStore::with_clock(conn, clock).expect("open store");

    let first_at = instant("2026-08-20T09:30:00Z");
    let definition = store
        .create_definition(&calendar_definition(
            "stale-trigger",
            crate::awareness::trigger::model::CalendarSchedule::Daily {
                local_time: chrono::NaiveTime::from_hms_opt(9, 30, 0).unwrap(),
                timezone: UTC_TZ,
            },
            first_at,
        ))
        .expect("create");

    let err = store
        .claim_due_occurrences(first_at, 10)
        .expect_err("stale advance rejected");
    assert!(
        err.to_string()
            .contains("calendar next fire advancement rejected"),
        "got: {err}"
    );
    assert!(store
        .list_runs(definition.trigger_id(), 10)
        .expect("list")
        .is_empty());
    assert_eq!(
        store
            .find_definition(definition.trigger_id())
            .expect("find")
            .expect("present")
            .next_fire_at(),
        Some(&first_at)
    );
}

// ---------- 驾驶周期（Java SqliteDrivingCycleMaterializationTest 之外的
// store 级独有防线：驱动周期服务注入面在构造期可用） ----------

#[test]
fn store_accepts_driving_cycle_service_injection() {
    // Java 3 参构造器的装配面冒烟（行为面在 materialize_tests 覆盖）。
    let conn = Connection::open_in_memory().expect("open in-memory db");
    let store = SqliteTriggerStore::with_driving_cycle_service(
        conn,
        fixed_clock(),
        Some(Arc::new(InMemoryDrivingCycleService::new())),
    )
    .expect("open store");
    assert_eq!(store.schema_version().expect("schema version"), 2);
}
