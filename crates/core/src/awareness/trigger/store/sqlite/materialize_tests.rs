//! 物化测试族（Java `Sqlite{Event,MultiEvent,Signal,MultiSignal,Mixed,
//! AllOfEvent,AnyOfEventOr,AnyOfSignal,AnyOfMixed,TopLevelAnyOf,
//! DrivingCycle}MaterializationTest` 共 11 个文件）。
//!
//! Java 的 `@TempDir` 文件库（restart 双阶段用例）→ 手搓临时路径；
//! 其余用 `Connection::open_in_memory()`。Fake 端口以 `Mutex` 内部可变 +
//! `Arc` 共享（Java 测试直改端口字段）。Java `Thread.sleep(2)` 的
//! createdAt 差 → 显式 createdAt（确定性，语义同为按 createdAt 排序）。

use chrono::{DateTime, TimeZone, Utc};
use rusqlite::Connection;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::awareness::information::{
    EventCapability, EventSemanticKind, InformationCapability, InformationCenterPort,
    InformationEvent, QueryRequest, QueryResult, QuerySignalCapability, SubscriptionHandle,
    SubscriptionRequest,
};
use crate::awareness::trigger::composite::ConditionSemanticValidator;
use crate::awareness::trigger::cycle::{
    InMemoryAggregateEdgeState, InMemoryDrivingCycleService, InMemorySignalEdgeState,
};
use crate::awareness::trigger::model::{
    AgentAction, CalendarSchedule, SignalExecutionStrategy, SignalOperator, TimeScope,
    TriggerAction, TriggerCondition, TriggerDefinition, TriggerRunStatus,
};
use crate::awareness::trigger::source::{Clock, FixedClock, SystemClock};
use crate::awareness::trigger::store::sqlite::SqliteTriggerStore;
use crate::awareness::trigger::store::TriggerStore;

const DEVICE: &str = "demo-device-001";
const TEMP_URI: &str = "car://Vehicle/Cabin/Climate/InteriorTemperature";
const PM25_URI: &str = "car://Vehicle/Cabin/Climate/InteriorPM25";
const SEAT_URI: &str = "car://Vehicle/Cabin/Seat/DetectStatus/Row1/Pos1";
const WEATHER_URI: &str = "car://Vehicle/Body/Weather/Condition";
const WIN1_URI: &str = "car://Win1";
const WIN2_URI: &str = "car://Win2";

fn instant(text: &str) -> DateTime<Utc> {
    text.parse().expect("valid instant")
}

fn system_clock() -> Arc<dyn Clock> {
    Arc::new(SystemClock)
}

fn fixed_clock(at: DateTime<Utc>) -> Arc<dyn Clock> {
    Arc::new(FixedClock::new(at))
}

fn action(intent: &str) -> TriggerAction {
    let mut input = HashMap::new();
    input.insert("intent".to_owned(), Value::String(intent.into()));
    TriggerAction::Agent(AgentAction::new("system-agent", input))
}

fn event_at(event_id: &str, event_type: &str, at: DateTime<Utc>) -> InformationEvent {
    InformationEvent::new(
        event_id,
        event_type,
        DEVICE,
        None,
        None,
        None,
        at,
        None,
        HashMap::new(),
    )
    .expect("valid event")
}

fn event_with_subject(
    event_id: &str,
    event_type: &str,
    at: DateTime<Utc>,
    subject: &str,
) -> InformationEvent {
    InformationEvent::new(
        event_id,
        event_type,
        DEVICE,
        Some(subject.to_owned()),
        None,
        None,
        at,
        None,
        HashMap::new(),
    )
    .expect("valid event")
}

fn signals(entries: &[(&str, f64)]) -> HashMap<String, Value> {
    entries
        .iter()
        .map(|(uri, value)| ((*uri).to_owned(), Value::from(*value)))
        .collect()
}

fn create_task(
    store: &SqliteTriggerStore,
    trigger_id: &str,
    device_id: &str,
    condition: TriggerCondition,
    created_at: DateTime<Utc>,
) -> crate::awareness::trigger::model::TriggerDefinition {
    let def = TriggerDefinition::builder()
        .trigger_id(trigger_id)
        .owner_id("demo-user")
        .device_id(device_id)
        .delivery_key(format!("demo-user:{device_id}"))
        .name(trigger_id)
        .condition(condition)
        .action(action("open window"))
        .revision(1)
        .next_fire_at(None)
        .enabled(true)
        .created_at(Some(created_at))
        .updated_at(Some(created_at))
        .build();
    store.create_definition(&def).expect("create definition")
}

fn temp_db_path(tag: &str) -> String {
    let name = format!(
        "jiuwen-awareness-materialize-{tag}-{}.sqlite",
        uuid::Uuid::new_v4()
    );
    std::env::temp_dir()
        .join(name)
        .to_string_lossy()
        .into_owned()
}

fn signal_leaf(uri: &str, operator: SignalOperator, threshold: f64) -> TriggerCondition {
    TriggerCondition::signal_threshold(
        uri,
        operator,
        threshold,
        None,
        SignalExecutionStrategy::Edge,
        None,
    )
    .expect("valid signal leaf")
}

fn event_leaf(event_type: &str, once_per_cycle: bool, priority: i32) -> TriggerCondition {
    TriggerCondition::event(event_type, None, HashMap::new(), once_per_cycle, priority)
        .expect("valid event leaf")
}

// ---------- 能力目录与 Fake 端口 ----------

fn state_cap(
    event_type: &str,
    state_key: &str,
    state_value: Value,
    signal_uri: Option<&str>,
    signal_value: Option<Value>,
) -> EventCapability {
    EventCapability::new(
        event_type,
        EventSemanticKind::StateTransition,
        Some(state_key.to_owned()),
        Some(state_value),
        signal_uri.map(str::to_owned),
        signal_value,
        None,
    )
    .expect("valid state capability")
}

fn occurrence_cap(event_type: &str, window_ms: i64) -> EventCapability {
    EventCapability::new(
        event_type,
        EventSemanticKind::Occurrence,
        None,
        None,
        None,
        None,
        Some(window_ms),
    )
    .expect("valid occurrence capability")
}

fn capability(events: Vec<EventCapability>, signal_uris: &[&str]) -> InformationCapability {
    let event_capabilities = events
        .into_iter()
        .map(|cap| (cap.event_type().to_owned(), cap))
        .collect();
    let query_signals = signal_uris
        .iter()
        .map(|uri| QuerySignalCapability::new(uri, 1000, 5000).expect("valid signal capability"))
        .map(|cap| (cap.uri().to_owned(), cap))
        .collect();
    InformationCapability::new(event_capabilities, query_signals)
}

/// Java 测试内嵌 Fake 端口的通用对应物（可变字段 → Mutex）。
struct FakePort {
    capability: InformationCapability,
    signal_values: Mutex<HashMap<String, Value>>,
    errors: Mutex<HashMap<String, String>>,
    query_observed_at: Mutex<DateTime<Utc>>,
    query_count: AtomicUsize,
}

impl FakePort {
    fn new(capability: InformationCapability) -> Self {
        Self {
            capability,
            signal_values: Mutex::new(HashMap::new()),
            errors: Mutex::new(HashMap::new()),
            query_observed_at: Mutex::new(instant("2026-09-03T01:00:00Z")),
            query_count: AtomicUsize::new(0),
        }
    }

    fn set_signal(&self, uri: &str, value: impl Into<Value>) {
        self.signal_values
            .lock()
            .expect("signal values lock")
            .insert(uri.to_owned(), value.into());
    }

    fn set_error(&self, uri: &str, error: &str) {
        self.errors
            .lock()
            .expect("errors lock")
            .insert(uri.to_owned(), error.to_owned());
    }

    fn clear_errors(&self) {
        self.errors.lock().expect("errors lock").clear();
    }

    fn query_count(&self) -> usize {
        self.query_count.load(Ordering::SeqCst)
    }
}

impl InformationCenterPort for FakePort {
    fn capabilities(&self) -> InformationCapability {
        self.capability.clone()
    }

    fn query(
        &self,
        request: QueryRequest,
    ) -> Result<QueryResult, crate::awareness::errors::AwarenessError> {
        self.query_count.fetch_add(1, Ordering::SeqCst);
        let signal_values = self.signal_values.lock().expect("signal values lock");
        let errors = self.errors.lock().expect("errors lock");
        let mut values = HashMap::new();
        let mut query_errors = HashMap::new();
        for uri in request.signal_uris() {
            if let Some(error) = errors.get(uri) {
                query_errors.insert(uri.clone(), error.clone());
            } else if let Some(value) = signal_values.get(uri) {
                values.insert(uri.clone(), value.clone());
            } else {
                query_errors.insert(uri.clone(), "not-found".to_owned());
            }
        }
        Ok(QueryResult::new(
            request.request_id().map(str::to_owned),
            values,
            query_errors,
            *self.query_observed_at.lock().expect("observed at lock"),
        ))
    }

    fn subscribe(
        &self,
        request: SubscriptionRequest,
    ) -> Result<SubscriptionHandle, crate::awareness::errors::AwarenessError> {
        SubscriptionHandle::new(
            "sub-1",
            request.consumer_id(),
            request.event_types().map(str::to_owned).collect(),
            Utc::now(),
        )
    }

    fn unsubscribe(
        &self,
        _subscription_id: &str,
    ) -> Result<(), crate::awareness::errors::AwarenessError> {
        Ok(())
    }
}

/// 多事件族能力（Java `SqliteMultiEventMaterializationTest.testCapability`）。
fn multi_event_capability() -> InformationCapability {
    capability(
        vec![
            state_cap(
                "driver.entered",
                "cabin.occupancy",
                Value::String("present".into()),
                Some(SEAT_URI),
                Some(Value::Bool(true)),
            ),
            state_cap(
                "driver.left",
                "cabin.occupancy",
                Value::String("absent".into()),
                Some(SEAT_URI),
                Some(Value::Bool(false)),
            ),
            state_cap(
                "weather.rain",
                "outside.weather",
                Value::String("rain".into()),
                Some(WEATHER_URI),
                Some(Value::from(1)),
            ),
            state_cap(
                "weather.clear",
                "outside.weather",
                Value::String("clear".into()),
                Some(WEATHER_URI),
                Some(Value::from(0)),
            ),
            occurrence_cap("navigation.arrived", 30_000),
        ],
        &[SEAT_URI, WEATHER_URI],
    )
}

/// 混合族能力（Java `SqliteMixedConditionMaterializationTest.testCapability`）。
fn mixed_capability() -> InformationCapability {
    capability(
        vec![state_cap(
            "driver.entered",
            "cabin.occupancy",
            Value::String("present".into()),
            Some(SEAT_URI),
            Some(Value::Bool(true)),
        )],
        &[SEAT_URI, TEMP_URI],
    )
}

/// AnyOf 事件族能力（Java `SqliteAnyOfEventOrMaterializationTest.capability`）。
fn anyof_event_or_capability() -> InformationCapability {
    capability(
        vec![
            state_cap(
                "weather.rain",
                "outside.weather",
                Value::String("rain".into()),
                None,
                None,
            ),
            state_cap(
                "weather.clear",
                "outside.weather",
                Value::String("clear".into()),
                None,
                None,
            ),
            occurrence_cap("door.opened", 300_000),
            occurrence_cap("trunk.opened", 300_000),
        ],
        &[TEMP_URI],
    )
}

/// AnyOf 混合族能力（Java `SqliteAnyOfMixedMaterializationTest.testCapability`）。
fn anyof_mixed_capability() -> InformationCapability {
    capability(
        vec![
            state_cap(
                "weather.rain",
                "outside.weather",
                Value::String("rain".into()),
                Some(WEATHER_URI),
                Some(Value::from(1)),
            ),
            state_cap(
                "weather.clear",
                "outside.weather",
                Value::String("clear".into()),
                Some(WEATHER_URI),
                Some(Value::from(0)),
            ),
        ],
        &[TEMP_URI, PM25_URI],
    )
}

/// 顶层 AnyOf 事件族能力（Java `TopLevelAnyOf.eventOnlyCapability`）。
fn event_only_capability() -> InformationCapability {
    capability(
        vec![
            occurrence_cap("door.opened", 300_000),
            occurrence_cap("trunk.opened", 300_000),
        ],
        &[],
    )
}

fn full_store(port: Option<Arc<FakePort>>) -> SqliteTriggerStore {
    full_store_on(
        Connection::open_in_memory().expect("open in-memory db"),
        port,
    )
}

fn full_store_on(conn: Connection, port: Option<Arc<FakePort>>) -> SqliteTriggerStore {
    let port = port.map(|port| port as Arc<dyn InformationCenterPort + Send + Sync>);
    SqliteTriggerStore::with_collaborators(
        conn,
        system_clock(),
        Some(Arc::new(InMemoryDrivingCycleService::new())),
        Some(Arc::new(InMemorySignalEdgeState::new())),
        port,
        Some(Arc::new(InMemoryAggregateEdgeState::new())),
    )
    .expect("open store")
}

// ---------- SqliteEventMaterializationTest ----------

fn simple_event_store() -> SqliteTriggerStore {
    let conn = Connection::open_in_memory().expect("open in-memory db");
    SqliteTriggerStore::with_clock(conn, system_clock()).expect("open store")
}

fn create_event_task(
    store: &SqliteTriggerStore,
    trigger_id: &str,
    event_type: &str,
    subject: Option<&str>,
    attributes: HashMap<String, Value>,
    priority: i32,
    created_at: DateTime<Utc>,
) -> TriggerDefinition {
    let condition = TriggerCondition::event(
        event_type,
        subject.map(str::to_owned),
        attributes,
        false,
        priority,
    )
    .expect("valid event condition");
    create_task(store, trigger_id, DEVICE, condition, created_at)
}

#[test]
fn event_matches_exact_event_type() {
    let store = simple_event_store();
    create_event_task(
        &store,
        "t1",
        "driving.started",
        None,
        HashMap::new(),
        100,
        instant("2026-09-01T00:00:00Z"),
    );
    let runs = store
        .materialize_event(&event_at("e1", "driving.started", Utc::now()), 16)
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status(), TriggerRunStatus::Accepted);
}

#[test]
fn event_does_not_match_different_event_type() {
    let store = simple_event_store();
    create_event_task(
        &store,
        "t2",
        "driving.started",
        None,
        HashMap::new(),
        100,
        instant("2026-09-01T00:00:00Z"),
    );
    let runs = store
        .materialize_event(&event_at("e2", "driver.entered", Utc::now()), 16)
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn event_matches_subject_when_present() {
    let store = simple_event_store();
    create_event_task(
        &store,
        "t3",
        "driving.started",
        Some("car://Vehicle/Body/Speed"),
        HashMap::new(),
        100,
        instant("2026-09-01T00:00:00Z"),
    );
    let matching = store
        .materialize_event(
            &event_with_subject(
                "e3",
                "driving.started",
                Utc::now(),
                "car://Vehicle/Body/Speed",
            ),
            16,
        )
        .expect("materialize");
    assert_eq!(matching.len(), 1);
    let non_matching = store
        .materialize_event(
            &event_with_subject("e3b", "driving.started", Utc::now(), "car://Other"),
            16,
        )
        .expect("materialize");
    assert!(non_matching.is_empty());
}

#[test]
fn event_matches_attributes_subset() {
    let store = simple_event_store();
    let mut required = HashMap::new();
    required.insert(
        "deviceId".to_owned(),
        Value::String("demo-device-001".into()),
    );
    create_event_task(
        &store,
        "t4",
        "driving.started",
        None,
        required,
        100,
        instant("2026-09-01T00:00:00Z"),
    );

    let mut actual = HashMap::new();
    actual.insert(
        "deviceId".to_owned(),
        Value::String("demo-device-001".into()),
    );
    actual.insert("extra".to_owned(), Value::String("ignored".into()));
    let ev = InformationEvent::new(
        "e4",
        "driving.started",
        DEVICE,
        Some("demo-device-001".into()),
        None,
        None,
        Utc::now(),
        None,
        actual,
    )
    .expect("valid event");
    let matching = store.materialize_event(&ev, 16).expect("materialize");
    assert_eq!(matching.len(), 1);
}

#[test]
fn event_does_not_match_disabled_definition() {
    let store = simple_event_store();
    let def = create_event_task(
        &store,
        "t5",
        "driving.started",
        None,
        HashMap::new(),
        100,
        instant("2026-09-01T00:00:00Z"),
    );
    let disabled = def.with_enabled(false, Utc::now());
    store
        .update_definition(def.revision(), &disabled)
        .expect("disable");

    let runs = store
        .materialize_event(&event_at("e5", "driving.started", Utc::now()), 16)
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn event_same_event_id_and_trigger_id_does_not_duplicate() {
    let store = simple_event_store();
    create_event_task(
        &store,
        "t6",
        "driving.started",
        None,
        HashMap::new(),
        100,
        instant("2026-09-01T00:00:00Z"),
    );
    let ev = event_at("e6", "driving.started", Utc::now());
    let first = store.materialize_event(&ev, 16).expect("materialize");
    assert_eq!(first.len(), 1);
    let second = store.materialize_event(&ev, 16).expect("materialize");
    assert!(second.is_empty());
}

#[test]
fn event_multiple_matches_ordered_by_priority_then_created_at() {
    // Java 以 Thread.sleep(2) 拉开 createdAt——显式时间戳确定性同语义。
    let store = simple_event_store();
    let t0 = instant("2026-09-01T00:00:00Z");
    create_event_task(
        &store,
        "low",
        "driving.started",
        None,
        HashMap::new(),
        200,
        t0,
    );
    create_event_task(
        &store,
        "high",
        "driving.started",
        None,
        HashMap::new(),
        10,
        t0 + chrono::Duration::milliseconds(1),
    );
    create_event_task(
        &store,
        "mid",
        "driving.started",
        None,
        HashMap::new(),
        100,
        t0 + chrono::Duration::milliseconds(2),
    );

    let runs = store
        .materialize_event(&event_at("e7", "driving.started", Utc::now()), 16)
        .expect("materialize");
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[0].trigger_id(), "high");
    assert_eq!(runs[1].trigger_id(), "mid");
    assert_eq!(runs[2].trigger_id(), "low");
}

#[test]
fn event_limit_caps_created_runs() {
    let store = simple_event_store();
    let t0 = instant("2026-09-01T00:00:00Z");
    create_event_task(
        &store,
        "a",
        "driving.started",
        None,
        HashMap::new(),
        100,
        t0,
    );
    create_event_task(
        &store,
        "b",
        "driving.started",
        None,
        HashMap::new(),
        100,
        t0,
    );
    let runs = store
        .materialize_event(&event_at("e8", "driving.started", Utc::now()), 1)
        .expect("materialize");
    assert_eq!(runs.len(), 1);
}

// ---------- SqliteMultiEventMaterializationTest ----------

fn multi_event_store() -> (SqliteTriggerStore, Arc<FakePort>) {
    let port = Arc::new(FakePort::new(multi_event_capability()));
    (full_store(Some(port.clone())), port)
}

fn multi_event_leaves() -> Vec<TriggerCondition> {
    vec![
        event_leaf("weather.rain", false, 100),
        event_leaf("driver.entered", false, 100),
    ]
}

#[test]
fn rain_then_entered_fires_exactly_once() {
    let (store, _port) = multi_event_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(
        &store,
        "t1",
        DEVICE,
        TriggerCondition::all_of(multi_event_leaves()).expect("all-of"),
        Utc::now(),
    );

    let after_rain = store
        .materialize_event(&event_at("e1", "weather.rain", t0), 10)
        .expect("materialize");
    assert!(after_rain.is_empty());

    let after_entered = store
        .materialize_event(
            &event_at("e2", "driver.entered", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    assert_eq!(after_entered.len(), 1);
    assert_eq!(after_entered[0].trigger_id(), "t1");
    assert_eq!(after_entered[0].status(), TriggerRunStatus::Accepted);

    // 同周期内第二个 driver.entered（不同 eventId）不得重复：整表达式
    // 边沿已 armed。
    let duplicate = store
        .materialize_event(
            &event_at("e3", "driver.entered", t0 + chrono::Duration::seconds(2)),
            10,
        )
        .expect("materialize");
    assert!(duplicate.is_empty());
}

#[test]
fn entered_then_rain_fires_exactly_once() {
    let (store, _port) = multi_event_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(
        &store,
        "t2",
        DEVICE,
        TriggerCondition::all_of(vec![
            event_leaf("driver.entered", false, 100),
            event_leaf("weather.rain", false, 100),
        ])
        .expect("all-of"),
        Utc::now(),
    );

    let after_entered = store
        .materialize_event(&event_at("e1", "driver.entered", t0), 10)
        .expect("materialize");
    assert!(after_entered.is_empty());

    let after_rain = store
        .materialize_event(
            &event_at("e2", "weather.rain", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    assert_eq!(after_rain.len(), 1);
    assert_eq!(after_rain[0].trigger_id(), "t2");

    // 组合保持 TRUE → 无新边沿。
    let duplicate = store
        .materialize_event(
            &event_at("e3", "weather.rain", t0 + chrono::Duration::seconds(2)),
            10,
        )
        .expect("materialize");
    assert!(duplicate.is_empty());
}

#[test]
fn weather_clear_invalidates_and_next_rain_re_fires() {
    let (store, _port) = multi_event_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(
        &store,
        "t3",
        DEVICE,
        TriggerCondition::all_of(multi_event_leaves()).expect("all-of"),
        Utc::now(),
    );

    store
        .materialize_event(&event_at("e1", "weather.rain", t0), 10)
        .expect("materialize");
    let first = store
        .materialize_event(
            &event_at("e2", "driver.entered", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    assert_eq!(first.len(), 1);

    // weather.clear 把 outside.weather 置 clear → rain 叶 FALSE → 重臂。
    let after_clear = store
        .materialize_event(
            &event_at("e3", "weather.clear", t0 + chrono::Duration::seconds(2)),
            10,
        )
        .expect("materialize");
    assert!(after_clear.is_empty());

    // 再次下雨 → 复合 TRUE → 新边沿触发。
    let refire = store
        .materialize_event(
            &event_at("e4", "weather.rain", t0 + chrono::Duration::seconds(3)),
            10,
        )
        .expect("materialize");
    assert_eq!(refire.len(), 1);
}

#[test]
fn driver_left_invalidates_and_next_entered_re_fires() {
    let (store, _port) = multi_event_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(
        &store,
        "t4",
        DEVICE,
        TriggerCondition::all_of(multi_event_leaves()).expect("all-of"),
        Utc::now(),
    );

    store
        .materialize_event(&event_at("e1", "weather.rain", t0), 10)
        .expect("materialize");
    let first = store
        .materialize_event(
            &event_at("e2", "driver.entered", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    assert_eq!(first.len(), 1);

    // driver.left 把 cabin.occupancy 置 absent → entered 叶 FALSE → 重臂；
    // driver.left 同时关闭驾驶周期。
    let after_left = store
        .materialize_event(
            &event_at("e3", "driver.left", t0 + chrono::Duration::seconds(2)),
            10,
        )
        .expect("materialize");
    assert!(after_left.is_empty());

    // driver.entered 开新周期并置 present → 复合 TRUE → 触发。
    let refire = store
        .materialize_event(
            &event_at("e4", "driver.entered", t0 + chrono::Duration::seconds(3)),
            10,
        )
        .expect("materialize");
    assert_eq!(refire.len(), 1);
}

#[test]
fn duplicate_event_id_does_not_duplicate_run() {
    let (store, _port) = multi_event_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(
        &store,
        "t5",
        DEVICE,
        TriggerCondition::all_of(multi_event_leaves()).expect("all-of"),
        Utc::now(),
    );

    store
        .materialize_event(&event_at("e1", "weather.rain", t0), 10)
        .expect("materialize");
    let first = store
        .materialize_event(
            &event_at("e2", "driver.entered", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    assert_eq!(first.len(), 1);

    // 同 eventId + occurredAt 重放 → 状态不变，边沿 armed → 无 run。
    let duplicate = store
        .materialize_event(
            &event_at("e2", "driver.entered", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    assert!(duplicate.is_empty());
}

#[test]
fn stale_occurred_at_does_not_overwrite_newer_state() {
    let (store, _port) = multi_event_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(
        &store,
        "t6",
        DEVICE,
        TriggerCondition::all_of(multi_event_leaves()).expect("all-of"),
        Utc::now(),
    );

    // rain@T0+1 与 present@T0+2 → 触发。
    store
        .materialize_event(
            &event_at("e1", "weather.rain", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    let first = store
        .materialize_event(
            &event_at("e2", "driver.entered", t0 + chrono::Duration::seconds(2)),
            10,
        )
        .expect("materialize");
    assert_eq!(first.len(), 1);

    // 更旧的 driver.left@T0 不得把 cabin.occupancy 覆写为 absent（否则
    // 后续 rain 不会再触发——状态仍是 absent）。
    let stale_left = store
        .materialize_event(&event_at("e3", "driver.left", t0), 10)
        .expect("materialize");
    assert!(stale_left.is_empty());

    // clear@T0+3 → outside.weather=clear → FALSE → 重臂。
    store
        .materialize_event(
            &event_at("e4", "weather.clear", t0 + chrono::Duration::seconds(3)),
            10,
        )
        .expect("materialize");

    // rain@T0+4 → 复合 TRUE（stale left 被忽略，occupancy 仍 present）→ 触发。
    let refire = store
        .materialize_event(
            &event_at("e5", "weather.rain", t0 + chrono::Duration::seconds(4)),
            10,
        )
        .expect("materialize");
    assert_eq!(
        refire.len(),
        1,
        "stale driver.left must not have overwritten cabin.occupancy"
    );
}

#[test]
fn once_per_cycle_composite_fires_once_per_cycle() {
    let (store, _port) = multi_event_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(
        &store,
        "t7",
        DEVICE,
        TriggerCondition::all_of(vec![
            event_leaf("weather.rain", false, 100),
            event_leaf("driver.entered", true, 100),
        ])
        .expect("all-of"),
        Utc::now(),
    );

    store
        .materialize_event(&event_at("e1", "weather.rain", t0), 10)
        .expect("materialize");
    let first = store
        .materialize_event(
            &event_at("e2", "driver.entered", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    assert_eq!(first.len(), 1);

    // 同周期、不同 eventId → 周期键去重 + 边沿 armed。
    store
        .materialize_event(
            &event_at("e3", "weather.rain", t0 + chrono::Duration::seconds(2)),
            10,
        )
        .expect("materialize");
    let duplicate = store
        .materialize_event(
            &event_at("e4", "driver.entered", t0 + chrono::Duration::seconds(3)),
            10,
        )
        .expect("materialize");
    assert!(duplicate.is_empty());

    // driver.left 关周期并置 absent → 重臂。
    store
        .materialize_event(
            &event_at("e5", "driver.left", t0 + chrono::Duration::seconds(4)),
            10,
        )
        .expect("materialize");

    // 新周期：rain + entered → 再触发。
    store
        .materialize_event(
            &event_at("e6", "weather.rain", t0 + chrono::Duration::seconds(5)),
            10,
        )
        .expect("materialize");
    let refire = store
        .materialize_event(
            &event_at("e7", "driver.entered", t0 + chrono::Duration::seconds(6)),
            10,
        )
        .expect("materialize");
    assert_eq!(refire.len(), 1);
}

#[test]
fn restart_builds_baseline_and_does_not_replay_historical_edge() {
    let db = temp_db_path("restart-multi-event");
    let t0 = instant("2026-09-03T02:00:00Z");

    // 阶段 1：建任务并触发一次。
    let port1 = Arc::new(FakePort::new(multi_event_capability()));
    port1.set_signal(SEAT_URI, Value::Bool(true));
    port1.set_signal(WEATHER_URI, Value::from(1));
    let store1 = full_store_on(Connection::open(&db).expect("open db"), Some(port1));
    create_task(
        &store1,
        "t-restart",
        DEVICE,
        TriggerCondition::all_of(multi_event_leaves()).expect("all-of"),
        Utc::now(),
    );
    store1
        .materialize_event(&event_at("e1", "weather.rain", t0), 10)
        .expect("materialize");
    let first_fire = store1
        .materialize_event(
            &event_at("e2", "driver.entered", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    assert_eq!(first_fire.len(), 1);
    drop(store1);

    // 阶段 2：同库重开 store。基线查询 Seat=true → present、Weather=1 →
    // rain。基线 TRUE 但不得触发（无历史边沿重放）。
    let port2 = Arc::new(FakePort::new(multi_event_capability()));
    port2.set_signal(SEAT_URI, Value::Bool(true));
    port2.set_signal(WEATHER_URI, Value::from(1));
    let store2 = full_store_on(Connection::open(&db).expect("open db"), Some(port2));

    // 保持复合 TRUE 的事件（rain 已 true）不得创建 run——这是被抑制的
    // 重启首快照。
    let restart_true = store2
        .materialize_event(
            &event_at("e3", "weather.rain", t0 + chrono::Duration::seconds(10)),
            10,
        )
        .expect("materialize");
    assert!(restart_true.is_empty());

    // clear → FALSE → prime（放行下一个上升沿）。
    store2
        .materialize_event(
            &event_at("e4", "weather.clear", t0 + chrono::Duration::seconds(11)),
            10,
        )
        .expect("materialize");

    // rain → TRUE → 新边沿触发。
    let refire = store2
        .materialize_event(
            &event_at("e5", "weather.rain", t0 + chrono::Duration::seconds(12)),
            10,
        )
        .expect("materialize");
    assert_eq!(refire.len(), 1);
}

#[test]
fn occurrence_window_expiry_re_arms_and_next_occurrence_fires_again() {
    let (store, _port) = multi_event_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(
        &store,
        "t9",
        DEVICE,
        TriggerCondition::all_of(vec![
            event_leaf("navigation.arrived", false, 100),
            event_leaf("driver.entered", false, 100),
        ])
        .expect("all-of"),
        Utc::now(),
    );

    // driver.entered 置 present；尚无 arrival → occurrence 叶 FALSE。
    store
        .materialize_event(&event_at("e1", "driver.entered", t0), 10)
        .expect("materialize");

    // 窗口内 arrival + present → TRUE → 触发。
    let first = store
        .materialize_event(
            &event_at(
                "e2",
                "navigation.arrived",
                t0 + chrono::Duration::seconds(1),
            ),
            10,
        )
        .expect("materialize");
    assert_eq!(first.len(), 1);

    // 窗口过期后 occurrence 失效 → 复合 FALSE → 重臂。不得依赖下一次回调。
    let after_expiry = t0
        + chrono::Duration::seconds(1)
        + chrono::Duration::seconds(30)
        + chrono::Duration::seconds(1);
    store
        .reevaluate_expired_occurrences(after_expiry)
        .expect("reevaluate");

    // 窗口内新 arrival → TRUE → 再触发（边沿已重臂）。
    let refire = store
        .materialize_event(
            &event_at(
                "e3",
                "navigation.arrived",
                t0 + chrono::Duration::seconds(40),
            ),
            10,
        )
        .expect("materialize");
    assert_eq!(refire.len(), 1);
}

#[test]
fn state_leaf_with_subject_filter_only_updates_on_matching_subject() {
    let (store, _port) = multi_event_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    let seat_filtered = TriggerCondition::event(
        "driver.entered",
        Some("seat-1".into()),
        HashMap::new(),
        false,
        100,
    )
    .expect("valid event");
    create_task(
        &store,
        "t10",
        DEVICE,
        TriggerCondition::all_of(vec![event_leaf("weather.rain", false, 100), seat_filtered])
            .expect("all-of"),
        Utc::now(),
    );

    store
        .materialize_event(&event_at("e1", "weather.rain", t0), 10)
        .expect("materialize");

    // subject 不匹配的 driver.entered 不得更新 cabin.occupancy。
    let wrong_subject = store
        .materialize_event(
            &event_with_subject(
                "e2",
                "driver.entered",
                t0 + chrono::Duration::seconds(1),
                "seat-2",
            ),
            10,
        )
        .expect("materialize");
    assert!(wrong_subject.is_empty());

    // subject 匹配的 driver.entered 更新状态 → 触发。
    let matching = store
        .materialize_event(
            &event_with_subject(
                "e3",
                "driver.entered",
                t0 + chrono::Duration::seconds(2),
                "seat-1",
            ),
            10,
        )
        .expect("materialize");
    assert_eq!(matching.len(), 1);
}

#[test]
fn entered_and_left_rejected_by_semantic_validator() {
    // Java 该用例直测 ConditionSemanticValidator（不经 store），此处同。
    let capability = multi_event_capability();
    let validator = ConditionSemanticValidator::new(&capability);
    let conflicting = TriggerCondition::all_of(vec![
        event_leaf("driver.entered", false, 100),
        event_leaf("driver.left", false, 100),
    ])
    .expect("all-of");
    let err = validator
        .validate(&conflicting)
        .expect_err("conflicting state events rejected");
    let message = err.to_string();
    assert!(message.contains("cabin.occupancy"), "got: {message}");
    assert!(message.contains("present"), "got: {message}");
    assert!(message.contains("absent"), "got: {message}");
}

#[test]
fn composite_priority_is_min_of_leaf_priorities_for_ordering() {
    let (store, _port) = multi_event_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    // 复合 effective min = 50。
    create_task(
        &store,
        "low",
        DEVICE,
        TriggerCondition::all_of(vec![
            event_leaf("weather.rain", false, 50),
            event_leaf("driver.entered", false, 200),
        ])
        .expect("all-of"),
        Utc::now(),
    );
    // 复合 effective min = 10。
    create_task(
        &store,
        "high",
        DEVICE,
        TriggerCondition::all_of(vec![
            event_leaf("weather.rain", false, 10),
            event_leaf("driver.entered", false, 100),
        ])
        .expect("all-of"),
        Utc::now(),
    );

    // 预置 rain，使两个复合只差 driver.entered。
    store
        .materialize_event(&event_at("e-pre", "weather.rain", t0), 10)
        .expect("materialize");

    // 单个 driver.entered 同时满足两个复合。排序：high（min=10）在前。
    let runs = store
        .materialize_event(
            &event_at("e1", "driver.entered", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].trigger_id(), "high");
    assert_eq!(runs[1].trigger_id(), "low");
}

// ---------- SqliteSignalMaterializationTest ----------

fn signal_store() -> SqliteTriggerStore {
    let conn = Connection::open_in_memory().expect("open in-memory db");
    SqliteTriggerStore::with_signal_edge_state(
        conn,
        system_clock(),
        None,
        Some(Arc::new(InMemorySignalEdgeState::new())),
    )
    .expect("open store")
}

fn edge_signal(sustained_ms: Option<i64>, cooldown_ms: Option<i64>) -> TriggerCondition {
    TriggerCondition::signal_threshold(
        TEMP_URI,
        SignalOperator::Gt,
        30.0,
        sustained_ms,
        SignalExecutionStrategy::Edge,
        cooldown_ms,
    )
    .expect("valid signal")
}

fn periodic_signal(cooldown_ms: i64) -> TriggerCondition {
    TriggerCondition::signal_threshold(
        TEMP_URI,
        SignalOperator::Gt,
        30.0,
        None,
        SignalExecutionStrategy::Periodic,
        Some(cooldown_ms),
    )
    .expect("valid signal")
}

/// 上海墙钟 2026-08-31 的 hh:mm → UTC 时刻。
fn at_shanghai(hhmm: &str) -> DateTime<Utc> {
    let (h, m) = hhmm.split_once(':').expect("hh:mm");
    let h: i64 = h.parse().expect("hour");
    let m: u32 = m.parse().expect("minute");
    let utc_hour = ((h - 8 + 24) % 24) as u32;
    Utc.with_ymd_and_hms(2026, 8, 31, utc_hour, m, 0).unwrap()
}

fn use_chrono_tz() -> chrono_tz::Tz {
    chrono_tz::Tz::Asia__Shanghai
}

fn window_leaf(start: chrono::NaiveTime, end: Option<chrono::NaiveTime>) -> TriggerCondition {
    TriggerCondition::time_window(TimeScope::Daily, start, end, None, use_chrono_tz())
        .expect("valid window")
}

#[test]
fn signal_edge_fires_once_on_rise_and_blocks_while_true() {
    let store = signal_store();
    let t0 = instant("2026-09-01T12:30:00Z");
    create_task(&store, "t1", DEVICE, edge_signal(None, None), Utc::now());

    let first = store
        .materialize_signal(DEVICE, &signals(&[(TEMP_URI, 31.0)]), t0, 16)
        .expect("materialize");
    let second = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            t0 + chrono::Duration::seconds(1),
            16,
        )
        .expect("materialize");
    let third = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            t0 + chrono::Duration::seconds(2),
            16,
        )
        .expect("materialize");

    assert_eq!(first.len(), 1);
    assert!(second.is_empty());
    assert!(third.is_empty());
    assert_eq!(first[0].trigger_id(), "t1");
    assert_eq!(first[0].status(), TriggerRunStatus::Accepted);
}

#[test]
fn signal_edge_re_arms_after_false_and_fires_on_next_rise() {
    let store = signal_store();
    let t0 = instant("2026-09-01T12:30:00Z");
    create_task(&store, "t2", DEVICE, edge_signal(None, None), Utc::now());

    store
        .materialize_signal(DEVICE, &signals(&[(TEMP_URI, 31.0)]), t0, 16)
        .expect("materialize");
    store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 25.0)]),
            t0 + chrono::Duration::seconds(1),
            16,
        )
        .expect("materialize");
    let again = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            t0 + chrono::Duration::seconds(2),
            16,
        )
        .expect("materialize");
    assert_eq!(again.len(), 1);
}

#[test]
fn signal_edge_sustained_for_debounces_rising_edge() {
    let store = signal_store();
    let t0 = instant("2026-09-01T12:30:00Z");
    create_task(
        &store,
        "t3",
        DEVICE,
        edge_signal(Some(3_000), None),
        Utc::now(),
    );

    let immediate = store
        .materialize_signal(DEVICE, &signals(&[(TEMP_URI, 31.0)]), t0, 16)
        .expect("materialize");
    let short_of = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            t0 + chrono::Duration::seconds(2),
            16,
        )
        .expect("materialize");
    let sustained = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            t0 + chrono::Duration::seconds(3),
            16,
        )
        .expect("materialize");

    assert!(immediate.is_empty());
    assert!(short_of.is_empty());
    assert_eq!(sustained.len(), 1);
}

#[test]
fn signal_periodic_fires_on_cooldown_intervals() {
    let store = signal_store();
    let t0 = instant("2026-09-01T12:30:00Z");
    create_task(&store, "t4", DEVICE, periodic_signal(300_000), Utc::now());

    let first = store
        .materialize_signal(DEVICE, &signals(&[(TEMP_URI, 31.0)]), t0, 16)
        .expect("materialize");
    let within = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            t0 + chrono::Duration::minutes(1),
            16,
        )
        .expect("materialize");
    let at_boundary = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            t0 + chrono::Duration::minutes(5),
            16,
        )
        .expect("materialize");

    assert_eq!(first.len(), 1);
    assert!(within.is_empty());
    assert_eq!(at_boundary.len(), 1);
}

#[test]
fn signal_periodic_stops_firing_when_condition_goes_false() {
    let store = signal_store();
    let t0 = instant("2026-09-01T12:30:00Z");
    create_task(&store, "t5", DEVICE, periodic_signal(300_000), Utc::now());

    store
        .materialize_signal(DEVICE, &signals(&[(TEMP_URI, 31.0)]), t0, 16)
        .expect("materialize");
    let false_eval = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 25.0)]),
            t0 + chrono::Duration::seconds(10),
            16,
        )
        .expect("materialize");
    assert!(false_eval.is_empty());
}

#[test]
fn signal_all_of_time_window_and_signal_guard_respects_window() {
    let store = signal_store();
    let eight_pm = chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap();
    let ten_pm = chrono::NaiveTime::from_hms_opt(22, 0, 0).unwrap();
    let all_of = TriggerCondition::all_of(vec![
        window_leaf(eight_pm, Some(ten_pm)),
        periodic_signal(300_000),
    ])
    .expect("all-of");
    create_task(&store, "t6", DEVICE, all_of, Utc::now());

    // 窗口内 + 阈值之上 → 触发。
    let in_window = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            at_shanghai("20:30"),
            16,
        )
        .expect("materialize");
    // 窗口前 + 阈值之上 → 不触发。
    let before_window = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            at_shanghai("19:59"),
            16,
        )
        .expect("materialize");
    // 窗口内 + 阈值之下 → 不触发。
    let below_threshold = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 25.0)]),
            at_shanghai("20:31"),
            16,
        )
        .expect("materialize");

    assert_eq!(in_window.len(), 1);
    assert!(before_window.is_empty());
    assert!(below_threshold.is_empty());
}

#[test]
fn event_driven_def_is_not_touched_by_materialize_signal() {
    let store = signal_store();
    let condition = event_leaf("driver.entered", true, 100);
    create_task(&store, "t7", DEVICE, condition, Utc::now());

    let runs = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            instant("2026-09-01T12:30:00Z"),
            16,
        )
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn materialize_signal_is_scoped_to_the_queried_device() {
    let store = signal_store();
    create_task(
        &store,
        "t8",
        "device-A",
        edge_signal(None, None),
        Utc::now(),
    );

    let on_other_device = store
        .materialize_signal(
            "device-B",
            &signals(&[(TEMP_URI, 31.0)]),
            instant("2026-09-01T12:30:00Z"),
            16,
        )
        .expect("materialize");
    let on_own_device = store
        .materialize_signal(
            "device-A",
            &signals(&[(TEMP_URI, 31.0)]),
            instant("2026-09-01T12:30:00Z") + chrono::Duration::seconds(1),
            16,
        )
        .expect("materialize");

    assert!(on_other_device.is_empty());
    assert_eq!(on_own_device.len(), 1);
}

// ---------- SqliteMultiSignalMaterializationTest ----------

fn multi_signal_store() -> SqliteTriggerStore {
    let conn = Connection::open_in_memory().expect("open in-memory db");
    SqliteTriggerStore::with_collaborators(
        conn,
        system_clock(),
        None,
        Some(Arc::new(InMemorySignalEdgeState::new())),
        None,
        Some(Arc::new(InMemoryAggregateEdgeState::new())),
    )
    .expect("open store")
}

fn multi_signal_condition() -> TriggerCondition {
    TriggerCondition::all_of(vec![
        signal_leaf(TEMP_URI, SignalOperator::Ge, 28.0),
        signal_leaf(PM25_URI, SignalOperator::Gt, 30.0),
    ])
    .expect("all-of")
}

#[test]
fn both_signals_satisfied_creates_exactly_one_run() {
    let store = multi_signal_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(&store, "t1", DEVICE, multi_signal_condition(), Utc::now());

    let first = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0), (PM25_URI, 31.0)]),
            t0,
            10,
        )
        .expect("materialize");
    let second = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0), (PM25_URI, 31.0)]),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");

    assert_eq!(first.len(), 1);
    assert_eq!(first[0].trigger_id(), "t1");
    assert_eq!(first[0].status(), TriggerRunStatus::Accepted);
    assert!(second.is_empty());
}

#[test]
fn missing_one_signal_does_not_create_run() {
    let store = multi_signal_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(&store, "t2", DEVICE, multi_signal_condition(), Utc::now());

    let temp_only = store
        .materialize_signal(DEVICE, &signals(&[(TEMP_URI, 29.0)]), t0, 10)
        .expect("materialize");
    let pm25_only = store
        .materialize_signal(
            DEVICE,
            &signals(&[(PM25_URI, 31.0)]),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");

    assert!(temp_only.is_empty());
    assert!(pm25_only.is_empty());
}

#[test]
fn one_signal_false_re_arms_and_next_both_true_fires_again() {
    let store = multi_signal_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(&store, "t3", DEVICE, multi_signal_condition(), Utc::now());

    let first = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0), (PM25_URI, 31.0)]),
            t0,
            10,
        )
        .expect("materialize");
    let temp_dropped = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 25.0), (PM25_URI, 31.0)]),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    let again = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0), (PM25_URI, 31.0)]),
            t0 + chrono::Duration::seconds(2),
            10,
        )
        .expect("materialize");

    assert_eq!(first.len(), 1);
    assert!(temp_dropped.is_empty());
    assert_eq!(again.len(), 1);
}

#[test]
fn occurrence_key_is_composite_level_without_single_uri() {
    let store = multi_signal_store();
    create_task(&store, "t4", DEVICE, multi_signal_condition(), Utc::now());

    let runs = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0), (PM25_URI, 31.0)]),
            instant("2026-09-03T02:00:00Z"),
            10,
        )
        .expect("materialize");

    assert_eq!(runs.len(), 1);
    let occurrence_key = runs[0].occurrence_key();
    assert!(
        occurrence_key.starts_with("composite#"),
        "got: {occurrence_key}"
    );
    assert!(occurrence_key.contains("t4"));
    assert!(!occurrence_key.contains(TEMP_URI));
    assert!(!occurrence_key.contains(PM25_URI));
}

#[test]
fn whole_edge_does_not_repeat_while_both_signals_stay_true() {
    let store = multi_signal_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(&store, "t5", DEVICE, multi_signal_condition(), Utc::now());

    for seconds in [0, 1, 2, 3] {
        store
            .materialize_signal(
                DEVICE,
                &signals(&[(TEMP_URI, 29.0), (PM25_URI, 31.0)]),
                t0 + chrono::Duration::seconds(seconds),
                10,
            )
            .expect("materialize");
    }

    let runs = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0), (PM25_URI, 31.0)]),
            t0 + chrono::Duration::seconds(4),
            10,
        )
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn restart_with_first_snapshot_true_builds_baseline_and_does_not_fire() {
    let db = temp_db_path("restart-multi-signal");
    let t0 = instant("2026-09-03T02:00:00Z");

    // 阶段 1：建定义并触发一次。
    let conn = Connection::open(&db).expect("open db");
    let store1 = SqliteTriggerStore::with_collaborators(
        conn,
        system_clock(),
        None,
        Some(Arc::new(InMemorySignalEdgeState::new())),
        None,
        Some(Arc::new(InMemoryAggregateEdgeState::new())),
    )
    .expect("open store");
    create_task(
        &store1,
        "t-restart",
        DEVICE,
        multi_signal_condition(),
        Utc::now(),
    );
    let first_fire = store1
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0), (PM25_URI, 31.0)]),
            t0,
            10,
        )
        .expect("materialize");
    assert_eq!(first_fire.len(), 1);
    drop(store1);

    // 阶段 2：同库重建（模拟重启）。首个快照已 TRUE——只建基线不触发。
    let conn = Connection::open(&db).expect("open db");
    let store2 = SqliteTriggerStore::with_collaborators(
        conn,
        system_clock(),
        None,
        Some(Arc::new(InMemorySignalEdgeState::new())),
        None,
        Some(Arc::new(InMemoryAggregateEdgeState::new())),
    )
    .expect("open store");

    let restart_true = store2
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0), (PM25_URI, 31.0)]),
            t0 + chrono::Duration::seconds(10),
            10,
        )
        .expect("materialize");
    assert!(restart_true.is_empty());

    // 复合保持 TRUE（同一上升沿）→ 仍无 run。
    let still_true = store2
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0), (PM25_URI, 31.0)]),
            t0 + chrono::Duration::seconds(11),
            10,
        )
        .expect("materialize");
    assert!(still_true.is_empty());

    // 必须先观察到 FALSE。
    let goes_false = store2
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 25.0), (PM25_URI, 31.0)]),
            t0 + chrono::Duration::seconds(12),
            10,
        )
        .expect("materialize");
    assert!(goes_false.is_empty());

    // FALSE → TRUE 再上升 → 新边沿触发。
    let re_rise = store2
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0), (PM25_URI, 31.0)]),
            t0 + chrono::Duration::seconds(13),
            10,
        )
        .expect("materialize");
    assert_eq!(re_rise.len(), 1);
}

#[test]
fn required_signal_uris_reflects_definition_create_disable_delete() {
    let store = multi_signal_store();
    assert!(store.required_signal_uris(DEVICE).expect("uris").is_empty());

    create_task(
        &store,
        "t-uris",
        DEVICE,
        multi_signal_condition(),
        Utc::now(),
    );
    let uris = store.required_signal_uris(DEVICE).expect("uris");
    assert_eq!(uris.len(), 2);
    assert!(uris.contains(TEMP_URI));
    assert!(uris.contains(PM25_URI));

    // 禁用定义——URI 消失。
    let def = store
        .find_definition("t-uris")
        .expect("find")
        .expect("present");
    let disabled = def.with_enabled(false, Utc::now());
    store
        .update_definition(def.revision(), &disabled)
        .expect("disable");
    assert!(store.required_signal_uris(DEVICE).expect("uris").is_empty());

    // 重新启用——URI 回来。
    let disabled = store
        .find_definition("t-uris")
        .expect("find")
        .expect("present");
    let enabled = disabled.with_enabled(true, Utc::now());
    store
        .update_definition(disabled.revision(), &enabled)
        .expect("enable");
    assert_eq!(store.required_signal_uris(DEVICE).expect("uris").len(), 2);

    // 删除——URI 消失。
    let enabled = store
        .find_definition("t-uris")
        .expect("find")
        .expect("present");
    store
        .delete_definition("t-uris", enabled.revision())
        .expect("delete");
    assert!(store.required_signal_uris(DEVICE).expect("uris").is_empty());
}

#[test]
fn required_signal_uris_is_scoped_to_device() {
    let store = multi_signal_store();
    create_task(
        &store,
        "t-device-a",
        "device-A",
        multi_signal_condition(),
        Utc::now(),
    );
    create_task(
        &store,
        "t-device-b",
        "device-B",
        multi_signal_condition(),
        Utc::now(),
    );

    assert_eq!(
        store.required_signal_uris("device-A").expect("uris").len(),
        2
    );
    assert_eq!(
        store.required_signal_uris("device-B").expect("uris").len(),
        2
    );
    assert!(store
        .required_signal_uris("device-C")
        .expect("uris")
        .is_empty());
}

// ---------- SqliteMixedConditionMaterializationTest ----------

fn mixed_store() -> (SqliteTriggerStore, Arc<FakePort>) {
    let port = Arc::new(FakePort::new(mixed_capability()));
    (full_store(Some(port.clone())), port)
}

fn mixed_condition() -> TriggerCondition {
    TriggerCondition::all_of(vec![
        event_leaf("driver.entered", false, 100),
        signal_leaf(TEMP_URI, SignalOperator::Ge, 28.0),
    ])
    .expect("all-of")
}

#[test]
fn event_arrives_first_then_signal_satisfies_fires() {
    let (store, _port) = mixed_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(&store, "t1", DEVICE, mixed_condition(), Utc::now());

    // 事件先到 → 状态 present，但温度尚未满足。
    let after_event = store
        .materialize_event(&event_at("e1", "driver.entered", t0), 10)
        .expect("materialize");
    assert!(after_event.is_empty());

    // 信号轮询：温度满足 → 复合 TRUE → 触发。
    let after_signal = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0)]),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    assert_eq!(after_signal.len(), 1);
    assert_eq!(after_signal[0].trigger_id(), "t1");
    assert_eq!(after_signal[0].status(), TriggerRunStatus::Accepted);
}

#[test]
fn signal_satisfies_first_then_event_arrives_fires() {
    let (store, _port) = mixed_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(&store, "t2", DEVICE, mixed_condition(), Utc::now());

    // 信号已满足，但无事件 → 事件叶 UNKNOWN。
    let after_signal = store
        .materialize_signal(DEVICE, &signals(&[(TEMP_URI, 29.0)]), t0, 10)
        .expect("materialize");
    assert!(after_signal.is_empty());

    // 事件到达 → 状态 present、温度已满足 → 触发。
    let after_event = store
        .materialize_event(
            &event_at("e1", "driver.entered", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    assert_eq!(after_event.len(), 1);
    assert_eq!(after_event[0].trigger_id(), "t2");
}

#[test]
fn event_arrival_batch_queries_all_required_signals_once() {
    let (store, port) = mixed_store();
    create_task(&store, "t3", DEVICE, mixed_condition(), Utc::now());
    port.set_signal(TEMP_URI, Value::from(29.0));
    port.set_signal(SEAT_URI, Value::Bool(true));

    // 单个 driver.entered 事件须恰好触发一次批量查询（全部信号叶一次，
    // 而非每叶一次）。
    let before = port.query_count();
    store
        .materialize_event(
            &event_at("e1", "driver.entered", instant("2026-09-03T02:00:00Z")),
            10,
        )
        .expect("materialize");
    let after = port.query_count();
    assert_eq!(after - before, 1);
}

#[test]
fn partial_query_error_does_not_fire() {
    let (store, port) = mixed_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(&store, "t4", DEVICE, mixed_condition(), Utc::now());
    // 温度查询报错 → 信号叶 UNKNOWN → 不触发。
    port.set_error(TEMP_URI, "sensor-offline");

    let after_event = store
        .materialize_event(&event_at("e1", "driver.entered", t0), 10)
        .expect("materialize");
    assert!(after_event.is_empty());

    // 事件时查询失败后，后续好读数的信号轮询建立事实值 → 复合 TRUE → 触发。
    port.clear_errors();
    port.set_signal(TEMP_URI, Value::from(29.0));
    let after_signal = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0)]),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    assert_eq!(after_signal.len(), 1);
}

#[test]
fn absent_port_does_not_fire_mixed_composite() {
    // 无信息中心端口 → 信号守卫 UNKNOWN，不为 true。
    let conn = Connection::open_in_memory().expect("open in-memory db");
    let no_port_store = SqliteTriggerStore::with_collaborators(
        conn,
        system_clock(),
        Some(Arc::new(InMemoryDrivingCycleService::new())),
        Some(Arc::new(InMemorySignalEdgeState::new())),
        None,
        Some(Arc::new(InMemoryAggregateEdgeState::new())),
    )
    .expect("open store");
    create_task(&no_port_store, "t5", DEVICE, mixed_condition(), Utc::now());

    // 事件到但端口缺 → 信号 UNKNOWN → 不触发。
    let after_event = no_port_store
        .materialize_event(
            &event_at("e1", "driver.entered", instant("2026-09-03T02:00:00Z")),
            10,
        )
        .expect("materialize");
    assert!(after_event.is_empty());

    // 信号轮询有好读数但无事件事实（端口缺 → 无基线查询）→ 事件
    // UNKNOWN → 不触发。
    let after_signal = no_port_store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0)]),
            instant("2026-09-03T02:00:00Z") + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    assert!(after_signal.is_empty());
}

#[test]
fn whole_edge_fires_once_across_both_inputs() {
    let (store, port) = mixed_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(&store, "t6", DEVICE, mixed_condition(), Utc::now());

    // 事件路径先满足事件 + 信号。
    port.set_signal(TEMP_URI, Value::from(29.0));
    let first = store
        .materialize_event(&event_at("e1", "driver.entered", t0), 10)
        .expect("materialize");
    assert_eq!(first.len(), 1);

    // 同一满足值的后续信号轮询不得再触发——整表达式边沿已 armed。
    let duplicate = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0)]),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    assert!(duplicate.is_empty());
}

#[test]
fn signal_drops_false_re_arms_and_next_satisfaction_fires_again() {
    let (store, port) = mixed_store();
    let t0 = instant("2026-09-03T02:00:00Z");
    create_task(&store, "t7", DEVICE, mixed_condition(), Utc::now());
    port.set_signal(TEMP_URI, Value::from(29.0));

    store
        .materialize_event(&event_at("e1", "driver.entered", t0), 10)
        .expect("materialize");
    // 事件路径已触发（事件时信号良好）。经 listRuns 验证恰一条 run。
    assert_eq!(store.list_runs("t7", 10).expect("list").len(), 1);

    // 信号跌破阈值 → 复合 FALSE → 重臂。
    store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 25.0)]),
            t0 + chrono::Duration::seconds(2),
            10,
        )
        .expect("materialize");

    // 信号再满足 → 复合 TRUE → 新边沿触发。
    let refire = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 29.0)]),
            t0 + chrono::Duration::seconds(3),
            10,
        )
        .expect("materialize");
    assert_eq!(refire.len(), 1);
}

// ---------- SqliteAllOfEventMaterializationTest ----------

fn all_of_event_store() -> SqliteTriggerStore {
    simple_event_store()
}

fn all_of_event_task(
    store: &SqliteTriggerStore,
    trigger_id: &str,
    window: TriggerCondition,
    priority: i32,
) -> TriggerDefinition {
    let condition =
        TriggerCondition::all_of(vec![window, event_leaf("driver.entered", false, priority)])
            .expect("all-of");
    create_task(store, trigger_id, DEVICE, condition, Utc::now())
}

#[test]
fn all_of_with_time_window_matches_when_event_is_within_window() {
    let store = all_of_event_store();
    let eight_pm = chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap();
    let ten_pm = chrono::NaiveTime::from_hms_opt(22, 0, 0).unwrap();
    all_of_event_task(&store, "t1", window_leaf(eight_pm, Some(ten_pm)), 100);

    let runs = store
        .materialize_event(&event_at("e1", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");

    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "t1");
    assert_eq!(runs[0].status(), TriggerRunStatus::Accepted);
}

#[test]
fn all_of_with_time_window_does_not_match_when_event_is_before_window() {
    let store = all_of_event_store();
    let eight_pm = chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap();
    let ten_pm = chrono::NaiveTime::from_hms_opt(22, 0, 0).unwrap();
    all_of_event_task(&store, "t2", window_leaf(eight_pm, Some(ten_pm)), 100);

    let runs = store
        .materialize_event(&event_at("e2", "driver.entered", at_shanghai("19:59")), 16)
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn all_of_with_time_window_does_not_match_when_event_is_at_end_time() {
    let store = all_of_event_store();
    let eight_pm = chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap();
    let ten_pm = chrono::NaiveTime::from_hms_opt(22, 0, 0).unwrap();
    all_of_event_task(&store, "t3", window_leaf(eight_pm, Some(ten_pm)), 100);

    // 半开区间 [20:00, 22:00)：22:00 排除。
    let runs = store
        .materialize_event(&event_at("e3", "driver.entered", at_shanghai("22:00")), 16)
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn all_of_with_one_date_window_does_not_match_on_different_date() {
    let store = all_of_event_store();
    let eight_pm = chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap();
    let window = TriggerCondition::time_window(
        TimeScope::OneDate,
        eight_pm,
        None,
        chrono::NaiveDate::from_ymd_opt(2026, 8, 31),
        use_chrono_tz(),
    )
    .expect("valid window");
    all_of_event_task(&store, "t4", window, 100);

    // 次日同一墙钟时间 → 上海日历日不同。
    let next_day = at_shanghai("20:30") + chrono::Duration::days(1);
    let runs = store
        .materialize_event(&event_at("e4", "driver.entered", next_day), 16)
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn all_of_with_one_date_window_matches_on_specified_date() {
    let store = all_of_event_store();
    let eight_pm = chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap();
    let window = TriggerCondition::time_window(
        TimeScope::OneDate,
        eight_pm,
        None,
        chrono::NaiveDate::from_ymd_opt(2026, 8, 31),
        use_chrono_tz(),
    )
    .expect("valid window");
    all_of_event_task(&store, "t5", window, 100);

    let runs = store
        .materialize_event(&event_at("e5", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "t5");
}

#[test]
fn all_of_without_window_matches_like_legacy_event_condition() {
    let store = all_of_event_store();
    let condition =
        TriggerCondition::all_of(vec![event_leaf("driver.entered", false, 100)]).expect("all-of");
    create_task(&store, "t6", DEVICE, condition, Utc::now());

    let runs = store
        .materialize_event(&event_at("e6", "driver.entered", at_shanghai("03:00")), 16)
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "t6");
}

#[test]
fn all_of_does_not_match_different_event_type() {
    let store = all_of_event_store();
    let eight_pm = chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap();
    let ten_pm = chrono::NaiveTime::from_hms_opt(22, 0, 0).unwrap();
    all_of_event_task(&store, "t7", window_leaf(eight_pm, Some(ten_pm)), 100);

    let runs = store
        .materialize_event(&event_at("e7", "driver.left", at_shanghai("20:30")), 16)
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn all_of_and_legacy_task_both_match_and_ordered_by_event_condition_priority() {
    let store = all_of_event_store();
    let eight_pm = chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap();

    // legacy 任务高优先级（10）→ 先行。
    create_task(
        &store,
        "legacy",
        DEVICE,
        event_leaf("driver.entered", false, 10),
        Utc::now(),
    );
    // AllOf 任务低优先级（200）→ 后行。
    all_of_event_task(&store, "composite", window_leaf(eight_pm, None), 200);

    let runs = store
        .materialize_event(&event_at("e8", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].trigger_id(), "legacy");
    assert_eq!(runs[1].trigger_id(), "composite");
}

#[test]
fn all_of_task_shares_event_id_idempotency_with_same_event_id() {
    let store = all_of_event_store();
    let eight_pm = chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap();
    let ten_pm = chrono::NaiveTime::from_hms_opt(22, 0, 0).unwrap();
    all_of_event_task(&store, "t9", window_leaf(eight_pm, Some(ten_pm)), 100);

    let ev = event_at("e9", "driver.entered", at_shanghai("20:30"));
    let first = store.materialize_event(&ev, 16).expect("materialize");
    let second = store.materialize_event(&ev, 16).expect("materialize");

    assert_eq!(first.len(), 1);
    assert!(second.is_empty());
}

#[test]
fn limit_caps_all_of_materialized_runs() {
    let store = all_of_event_store();
    let eight_pm = chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap();
    all_of_event_task(&store, "a", window_leaf(eight_pm, None), 100);
    all_of_event_task(&store, "b", window_leaf(eight_pm, None), 100);

    let runs = store
        .materialize_event(&event_at("e10", "driver.entered", at_shanghai("20:30")), 1)
        .expect("materialize");
    assert_eq!(runs.len(), 1);
}

// ---------- SqliteAnyOfEventOrMaterializationTest ----------

fn anyof_event_or_store() -> (SqliteTriggerStore, Arc<FakePort>) {
    let port = Arc::new(FakePort::new(anyof_event_or_capability()));
    (full_store(Some(port.clone())), port)
}

fn rain_and_any_of_event_or_signal(trigger_id: &str, store: &SqliteTriggerStore) {
    // AllOf[weather.rain, AnyOf[door.opened, tempAbove(30)]]
    let any_of = TriggerCondition::any_of(vec![
        event_leaf("door.opened", false, 100),
        signal_leaf(TEMP_URI, SignalOperator::Gt, 30.0),
    ])
    .expect("any-of");
    let condition = TriggerCondition::all_of(vec![event_leaf("weather.rain", false, 100), any_of])
        .expect("all-of");
    create_task(store, trigger_id, DEVICE, condition, Utc::now());
}

fn time_window_and_any_of_events(trigger_id: &str, store: &SqliteTriggerStore) {
    // AllOf[TimeWindow, AnyOf[door.opened, trunk.opened]]
    let any_of = TriggerCondition::any_of(vec![
        event_leaf("door.opened", false, 100),
        event_leaf("trunk.opened", false, 100),
    ])
    .expect("any-of");
    let window = TriggerCondition::time_window(
        TimeScope::Daily,
        chrono::NaiveTime::from_hms_opt(0, 0, 0).unwrap(),
        None,
        None,
        chrono_tz::Tz::Etc__UTC,
    )
    .expect("valid window");
    let condition = TriggerCondition::all_of(vec![window, any_of]).expect("all-of");
    create_task(store, trigger_id, DEVICE, condition, Utc::now());
}

#[test]
fn all_of_with_any_of_event_or_fires_when_nested_event_occurs() {
    let (store, _port) = anyof_event_or_store();
    let t0 = instant("2026-09-08T02:00:00Z");
    rain_and_any_of_event_or_signal("g2-1", &store);

    store
        .materialize_event(&event_at("g2e1a", "weather.rain", t0), 10)
        .expect("materialize");
    let runs = store
        .materialize_event(
            &event_at("g2e1b", "door.opened", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");

    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "g2-1");
    assert_eq!(runs[0].status(), TriggerRunStatus::Accepted);
}

#[test]
fn all_of_with_any_of_event_or_fires_when_nested_signal_satisfies() {
    let (store, _port) = anyof_event_or_store();
    let t0 = instant("2026-09-08T02:00:00Z");
    rain_and_any_of_event_or_signal("g2-2", &store);

    store
        .materialize_event(&event_at("g2e2a", "weather.rain", t0), 10)
        .expect("materialize");
    let runs = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");

    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "g2-2");
}

#[test]
fn all_of_with_any_of_event_or_does_not_repeat_when_any_of_stays_true() {
    let (store, _port) = anyof_event_or_store();
    let t0 = instant("2026-09-08T02:00:00Z");
    rain_and_any_of_event_or_signal("g2-3", &store);

    store
        .materialize_event(&event_at("g2e3a", "weather.rain", t0), 10)
        .expect("materialize");
    store
        .materialize_event(
            &event_at("g2e3b", "door.opened", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    let after_expiry = t0 + chrono::Duration::minutes(6);
    let no_repeat = store
        .materialize_signal(DEVICE, &signals(&[(TEMP_URI, 31.0)]), after_expiry, 10)
        .expect("materialize");

    assert!(no_repeat.is_empty());
}

#[test]
fn all_of_with_any_of_event_or_re_arms_when_all_go_false_then_fires_again() {
    let (store, _port) = anyof_event_or_store();
    let t0 = instant("2026-09-08T02:00:00Z");
    rain_and_any_of_event_or_signal("g2-4", &store);

    store
        .materialize_event(&event_at("g2e4a", "weather.rain", t0), 10)
        .expect("materialize");
    store
        .materialize_event(
            &event_at("g2e4b", "door.opened", t0 + chrono::Duration::seconds(1)),
            10,
        )
        .expect("materialize");
    let after_expiry = t0 + chrono::Duration::minutes(6);
    store
        .materialize_signal(DEVICE, &signals(&[(TEMP_URI, 20.0)]), after_expiry, 10)
        .expect("materialize");
    let refire = store
        .materialize_event(
            &event_at(
                "g2e4c",
                "door.opened",
                after_expiry + chrono::Duration::seconds(1),
            ),
            10,
        )
        .expect("materialize");

    assert_eq!(refire.len(), 1);
    assert_eq!(refire[0].trigger_id(), "g2-4");
}

#[test]
fn all_of_with_time_window_and_any_of_events_fires_when_first_nested_event_occurs() {
    let (store, _port) = anyof_event_or_store();
    time_window_and_any_of_events("g2-5", &store);

    let runs = store
        .materialize_event(
            &event_at("g2e5a", "door.opened", instant("2026-09-08T02:00:00Z")),
            10,
        )
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "g2-5");
}

#[test]
fn all_of_with_time_window_and_any_of_events_fires_when_second_nested_event_occurs() {
    let (store, _port) = anyof_event_or_store();
    time_window_and_any_of_events("g2-6", &store);

    let runs = store
        .materialize_event(
            &event_at("g2e6a", "trunk.opened", instant("2026-09-08T02:00:00Z")),
            10,
        )
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "g2-6");
}

// ---------- SqliteAnyOfSignalMaterializationTest ----------

fn any_of_signal_store() -> SqliteTriggerStore {
    multi_signal_store()
}

fn rain_and_any_window_open(trigger_id: &str, store: &SqliteTriggerStore) {
    let any_window_open = TriggerCondition::any_of(vec![
        signal_leaf(WIN1_URI, SignalOperator::Gt, 0.0),
        signal_leaf(WIN2_URI, SignalOperator::Gt, 0.0),
    ])
    .expect("any-of");
    let condition = TriggerCondition::all_of(vec![
        signal_leaf("car://Weather", SignalOperator::Eq, 1.0),
        any_window_open,
    ])
    .expect("all-of");
    create_task(store, trigger_id, DEVICE, condition, Utc::now());
}

fn pure_any_of_composite(trigger_id: &str, store: &SqliteTriggerStore) {
    let any_window_open = TriggerCondition::any_of(vec![
        signal_leaf(WIN1_URI, SignalOperator::Gt, 0.0),
        signal_leaf(WIN2_URI, SignalOperator::Gt, 0.0),
    ])
    .expect("any-of");
    let condition = TriggerCondition::all_of(vec![any_window_open]).expect("all-of");
    create_task(store, trigger_id, DEVICE, condition, Utc::now());
}

fn three_signals(rain: f64, win1: f64, win2: f64) -> HashMap<String, Value> {
    signals(&[("car://Weather", rain), (WIN1_URI, win1), (WIN2_URI, win2)])
}

#[test]
fn all_of_containing_any_of_fires_when_first_nested_signal_satisfies() {
    let store = any_of_signal_store();
    rain_and_any_window_open("t1", &store);

    let runs = store
        .materialize_signal(
            DEVICE,
            &three_signals(1.0, 5.0, 0.0),
            instant("2026-09-08T02:00:00Z"),
            10,
        )
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "t1");
    assert_eq!(runs[0].status(), TriggerRunStatus::Accepted);
}

#[test]
fn all_of_containing_any_of_fires_when_second_nested_signal_satisfies() {
    let store = any_of_signal_store();
    rain_and_any_window_open("t2", &store);

    let runs = store
        .materialize_signal(
            DEVICE,
            &three_signals(1.0, 0.0, 7.0),
            instant("2026-09-08T02:00:00Z"),
            10,
        )
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "t2");
}

#[test]
fn all_of_containing_any_of_does_not_fire_when_all_nested_signals_false() {
    let store = any_of_signal_store();
    rain_and_any_window_open("t3", &store);

    let runs = store
        .materialize_signal(
            DEVICE,
            &three_signals(1.0, 0.0, 0.0),
            instant("2026-09-08T02:00:00Z"),
            10,
        )
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn all_of_containing_any_of_does_not_fire_when_direct_signal_false() {
    let store = any_of_signal_store();
    rain_and_any_window_open("t4", &store);

    let runs = store
        .materialize_signal(
            DEVICE,
            &three_signals(0.0, 5.0, 7.0),
            instant("2026-09-08T02:00:00Z"),
            10,
        )
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn all_of_containing_any_of_does_not_fire_when_nested_signals_missing() {
    let store = any_of_signal_store();
    rain_and_any_window_open("t5", &store);

    let runs = store
        .materialize_signal(
            DEVICE,
            &signals(&[("car://Weather", 1.0)]),
            instant("2026-09-08T02:00:00Z"),
            10,
        )
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn all_of_containing_any_of_whole_edge_does_not_repeat_while_staying_true() {
    let store = any_of_signal_store();
    let t0 = instant("2026-09-08T02:00:00Z");
    rain_and_any_window_open("t6", &store);

    store
        .materialize_signal(DEVICE, &three_signals(1.0, 5.0, 0.0), t0, 10)
        .expect("materialize");
    store
        .materialize_signal(
            DEVICE,
            &three_signals(1.0, 5.0, 0.0),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    let again = store
        .materialize_signal(
            DEVICE,
            &three_signals(1.0, 5.0, 0.0),
            t0 + chrono::Duration::seconds(2),
            10,
        )
        .expect("materialize");
    assert!(again.is_empty());
}

#[test]
fn all_of_containing_any_of_re_arms_when_all_nested_signals_go_false() {
    let store = any_of_signal_store();
    let t0 = instant("2026-09-08T02:00:00Z");
    rain_and_any_window_open("t7", &store);

    store
        .materialize_signal(DEVICE, &three_signals(1.0, 5.0, 0.0), t0, 10)
        .expect("materialize");
    store
        .materialize_signal(
            DEVICE,
            &three_signals(1.0, 0.0, 0.0),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    let refire = store
        .materialize_signal(
            DEVICE,
            &three_signals(1.0, 0.0, 8.0),
            t0 + chrono::Duration::seconds(2),
            10,
        )
        .expect("materialize");
    assert_eq!(refire.len(), 1);
    assert_eq!(refire[0].trigger_id(), "t7");
}

#[test]
fn pure_any_of_composite_fires_when_any_nested_signal_satisfies() {
    let store = any_of_signal_store();
    pure_any_of_composite("t8", &store);

    let runs = store
        .materialize_signal(
            DEVICE,
            &three_signals(0.0, 9.0, 0.0),
            instant("2026-09-08T02:00:00Z"),
            10,
        )
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "t8");
}

#[test]
fn pure_any_of_composite_does_not_fire_when_all_nested_signals_false() {
    let store = any_of_signal_store();
    pure_any_of_composite("t9", &store);

    let runs = store
        .materialize_signal(
            DEVICE,
            &three_signals(0.0, 0.0, 0.0),
            instant("2026-09-08T02:00:00Z"),
            10,
        )
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn required_signal_uris_recurses_into_any_of_nested_in_all_of() {
    let store = any_of_signal_store();
    rain_and_any_window_open("t-uris", &store);

    let uris = store.required_signal_uris(DEVICE).expect("uris");
    assert_eq!(uris.len(), 3);
    assert!(uris.contains("car://Weather"));
    assert!(uris.contains(WIN1_URI));
    assert!(uris.contains(WIN2_URI));
}

#[test]
fn required_signal_uris_recurses_into_pure_any_of_composite() {
    let store = any_of_signal_store();
    pure_any_of_composite("t-uris-pure", &store);

    let uris = store.required_signal_uris(DEVICE).expect("uris");
    assert_eq!(uris.len(), 2);
    assert!(uris.contains(WIN1_URI));
    assert!(uris.contains(WIN2_URI));
}

// ---------- SqliteAnyOfMixedMaterializationTest ----------

fn any_of_mixed_store() -> (SqliteTriggerStore, Arc<FakePort>) {
    let port = Arc::new(FakePort::new(anyof_mixed_capability()));
    (full_store(Some(port.clone())), port)
}

fn rain_and_any_signal_task(trigger_id: &str, store: &SqliteTriggerStore) {
    let any_signal = TriggerCondition::any_of(vec![
        signal_leaf(TEMP_URI, SignalOperator::Gt, 30.0),
        signal_leaf(PM25_URI, SignalOperator::Gt, 50.0),
    ])
    .expect("any-of");
    let condition =
        TriggerCondition::all_of(vec![event_leaf("weather.rain", false, 100), any_signal])
            .expect("all-of");
    create_task(store, trigger_id, DEVICE, condition, Utc::now());
}

fn rain_event(event_id: &str, at: DateTime<Utc>) -> InformationEvent {
    event_at(event_id, "weather.rain", at)
}

#[test]
fn any_of_mixed_event_path_fires_when_event_and_first_nested_signal_satisfy() {
    let (store, port) = any_of_mixed_store();
    rain_and_any_signal_task("m1", &store);
    port.set_signal(TEMP_URI, Value::from(31));

    let runs = store
        .materialize_event(&rain_event("e1", instant("2026-09-08T02:00:00Z")), 10)
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "m1");
    assert_eq!(runs[0].status(), TriggerRunStatus::Accepted);
}

#[test]
fn any_of_mixed_event_path_fires_when_event_and_second_nested_signal_satisfy() {
    let (store, port) = any_of_mixed_store();
    rain_and_any_signal_task("m2", &store);
    port.set_signal(PM25_URI, Value::from(60));

    let runs = store
        .materialize_event(&rain_event("e2", instant("2026-09-08T02:00:00Z")), 10)
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "m2");
}

#[test]
fn any_of_mixed_event_path_does_not_fire_when_all_nested_signals_false() {
    let (store, port) = any_of_mixed_store();
    rain_and_any_signal_task("m3", &store);
    port.set_signal(TEMP_URI, Value::from(20));
    port.set_signal(PM25_URI, Value::from(10));

    let runs = store
        .materialize_event(&rain_event("e3", instant("2026-09-08T02:00:00Z")), 10)
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn any_of_mixed_event_path_does_not_fire_when_nested_signals_missing() {
    let (store, _port) = any_of_mixed_store();
    rain_and_any_signal_task("m4", &store);

    let runs = store
        .materialize_event(&rain_event("e4", instant("2026-09-08T02:00:00Z")), 10)
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn any_of_mixed_signal_poll_fires_after_event_when_nested_signal_becomes_satisfying() {
    let (store, _port) = any_of_mixed_store();
    let t0 = instant("2026-09-08T02:00:00Z");
    rain_and_any_signal_task("m5", &store);

    // 事件先到但无信号值 → AnyOf UNKNOWN → 不触发。
    let after_event = store
        .materialize_event(&rain_event("e5", t0), 10)
        .expect("materialize");
    assert!(after_event.is_empty());

    // 信号轮询使首个嵌套信号过阈 → 触发。
    let after_signal = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    assert_eq!(after_signal.len(), 1);
    assert_eq!(after_signal[0].trigger_id(), "m5");
}

#[test]
fn any_of_mixed_signal_poll_does_not_fire_after_event_when_all_nested_signals_stay_false() {
    let (store, _port) = any_of_mixed_store();
    let t0 = instant("2026-09-08T02:00:00Z");
    rain_and_any_signal_task("m6", &store);

    store
        .materialize_event(&rain_event("e6", t0), 10)
        .expect("materialize");
    let after_signal = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 20.0), (PM25_URI, 10.0)]),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    assert!(after_signal.is_empty());
}

#[test]
fn any_of_mixed_required_signal_uris_include_any_of_nested_signals() {
    let (store, _port) = any_of_mixed_store();
    rain_and_any_signal_task("m-uris", &store);

    let uris = store.required_signal_uris(DEVICE).expect("uris");
    assert_eq!(uris.len(), 2);
    assert!(uris.contains(TEMP_URI));
    assert!(uris.contains(PM25_URI));
}

// ---------- SqliteTopLevelAnyOfMaterializationTest ----------

fn top_level_any_of_signal_store() -> SqliteTriggerStore {
    multi_signal_store()
}

fn top_level_any_of_signal(trigger_id: &str, store: &SqliteTriggerStore) {
    let condition = TriggerCondition::any_of(vec![
        signal_leaf(WIN1_URI, SignalOperator::Gt, 0.0),
        signal_leaf(WIN2_URI, SignalOperator::Gt, 0.0),
    ])
    .expect("any-of");
    create_task(store, trigger_id, DEVICE, condition, Utc::now());
}

fn window_signals(win1: f64, win2: f64) -> HashMap<String, Value> {
    signals(&[(WIN1_URI, win1), (WIN2_URI, win2)])
}

#[test]
fn top_level_any_of_fires_when_first_signal_satisfies() {
    let store = top_level_any_of_signal_store();
    top_level_any_of_signal("tl-sig-1", &store);

    let runs = store
        .materialize_signal(
            DEVICE,
            &window_signals(5.0, 0.0),
            instant("2026-09-08T02:00:00Z"),
            10,
        )
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "tl-sig-1");
    assert_eq!(runs[0].status(), TriggerRunStatus::Accepted);
}

#[test]
fn top_level_any_of_fires_when_second_signal_satisfies() {
    let store = top_level_any_of_signal_store();
    top_level_any_of_signal("tl-sig-2", &store);

    let runs = store
        .materialize_signal(
            DEVICE,
            &window_signals(0.0, 7.0),
            instant("2026-09-08T02:00:00Z"),
            10,
        )
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "tl-sig-2");
}

#[test]
fn top_level_any_of_does_not_fire_when_all_signals_false() {
    let store = top_level_any_of_signal_store();
    top_level_any_of_signal("tl-sig-3", &store);

    let runs = store
        .materialize_signal(
            DEVICE,
            &window_signals(0.0, 0.0),
            instant("2026-09-08T02:00:00Z"),
            10,
        )
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn top_level_any_of_whole_edge_does_not_repeat_while_staying_true() {
    let store = top_level_any_of_signal_store();
    let t0 = instant("2026-09-08T02:00:00Z");
    top_level_any_of_signal("tl-sig-4", &store);

    store
        .materialize_signal(DEVICE, &window_signals(5.0, 0.0), t0, 10)
        .expect("materialize");
    store
        .materialize_signal(
            DEVICE,
            &window_signals(5.0, 0.0),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    let again = store
        .materialize_signal(
            DEVICE,
            &window_signals(5.0, 0.0),
            t0 + chrono::Duration::seconds(2),
            10,
        )
        .expect("materialize");
    assert!(again.is_empty());
}

#[test]
fn top_level_any_of_re_arms_when_all_signals_go_false() {
    let store = top_level_any_of_signal_store();
    let t0 = instant("2026-09-08T02:00:00Z");
    top_level_any_of_signal("tl-sig-5", &store);

    store
        .materialize_signal(DEVICE, &window_signals(5.0, 0.0), t0, 10)
        .expect("materialize");
    store
        .materialize_signal(
            DEVICE,
            &window_signals(0.0, 0.0),
            t0 + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    let refire = store
        .materialize_signal(
            DEVICE,
            &window_signals(0.0, 8.0),
            t0 + chrono::Duration::seconds(2),
            10,
        )
        .expect("materialize");
    assert_eq!(refire.len(), 1);
    assert_eq!(refire[0].trigger_id(), "tl-sig-5");
}

#[test]
fn top_level_any_of_required_signal_uris_recurses() {
    let store = top_level_any_of_signal_store();
    top_level_any_of_signal("tl-sig-uris", &store);

    let uris = store.required_signal_uris(DEVICE).expect("uris");
    assert_eq!(uris.len(), 2);
    assert!(uris.contains(WIN1_URI));
    assert!(uris.contains(WIN2_URI));
}

// ----- 顶层纯事件 AnyOf（Gap 1 事件路径） -----

fn top_level_any_of_event_store() -> SqliteTriggerStore {
    let port = Arc::new(FakePort::new(event_only_capability()));
    full_store(Some(port))
}

fn top_level_any_of_event(trigger_id: &str, store: &SqliteTriggerStore) {
    let condition = TriggerCondition::any_of(vec![
        event_leaf("door.opened", false, 100),
        event_leaf("trunk.opened", false, 100),
    ])
    .expect("any-of");
    create_task(store, trigger_id, DEVICE, condition, Utc::now());
}

#[test]
fn top_level_any_of_fires_when_first_event_occurs() {
    let store = top_level_any_of_event_store();
    top_level_any_of_event("tl-evt-1", &store);

    let runs = store
        .materialize_event(
            &event_at("e1", "door.opened", instant("2026-09-08T02:00:00Z")),
            10,
        )
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "tl-evt-1");
    assert_eq!(runs[0].status(), TriggerRunStatus::Accepted);
}

#[test]
fn top_level_any_of_fires_when_second_event_occurs() {
    let store = top_level_any_of_event_store();
    top_level_any_of_event("tl-evt-2", &store);

    let runs = store
        .materialize_event(
            &event_at("e2", "trunk.opened", instant("2026-09-08T02:00:00Z")),
            10,
        )
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "tl-evt-2");
}

#[test]
fn top_level_any_of_event_edge_does_not_repeat_for_same_occurrence() {
    let store = top_level_any_of_event_store();
    top_level_any_of_event("tl-evt-3", &store);

    let ev = event_at("e3a", "door.opened", instant("2026-09-08T02:00:00Z"));
    store.materialize_event(&ev, 10).expect("materialize");
    let again = store.materialize_event(&ev, 10).expect("materialize");
    assert!(again.is_empty());
}

// ----- 顶层混合 event+signal AnyOf 与 TimeWindow AnyOf（Gap 1 混合路径） -----

fn top_level_mixed_store() -> (SqliteTriggerStore, Arc<FakePort>) {
    let port = Arc::new(FakePort::new(anyof_mixed_capability()));
    (full_store(Some(port.clone())), port)
}

fn top_level_any_of_mixed(trigger_id: &str, store: &SqliteTriggerStore) {
    let condition = TriggerCondition::any_of(vec![
        event_leaf("weather.rain", false, 100),
        signal_leaf(TEMP_URI, SignalOperator::Gt, 30.0),
    ])
    .expect("any-of");
    create_task(store, trigger_id, DEVICE, condition, Utc::now());
}

fn top_level_any_of_with_time_window(trigger_id: &str, store: &SqliteTriggerStore) {
    let condition = TriggerCondition::any_of(vec![
        signal_leaf(WIN1_URI, SignalOperator::Gt, 0.0),
        signal_leaf(WIN2_URI, SignalOperator::Gt, 0.0),
        TriggerCondition::time_window(
            TimeScope::Daily,
            chrono::NaiveTime::from_hms_opt(22, 0, 0).unwrap(),
            None,
            None,
            chrono_tz::Tz::Etc__UTC,
        )
        .expect("valid window"),
    ])
    .expect("any-of");
    create_task(store, trigger_id, DEVICE, condition, Utc::now());
}

#[test]
fn top_level_any_of_mixed_fires_when_event_arrives_and_signal_already_satisfies() {
    let (store, port) = top_level_mixed_store();
    top_level_any_of_mixed("tl-mix-1", &store);
    port.set_signal(TEMP_URI, Value::from(31));

    let runs = store
        .materialize_event(
            &event_at("me1", "weather.rain", instant("2026-09-08T02:00:00Z")),
            10,
        )
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "tl-mix-1");
}

#[test]
fn top_level_any_of_mixed_fires_when_signal_poll_satisfies_after_event() {
    let (store, _port) = top_level_mixed_store();
    top_level_any_of_mixed("tl-mix-2", &store);

    let runs = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            instant("2026-09-08T02:00:00Z") + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "tl-mix-2");
}

#[test]
fn top_level_any_of_mixed_shares_edge_key_between_event_and_signal_paths() {
    let (store, port) = top_level_mixed_store();
    top_level_any_of_mixed("tl-mix-3", &store);
    port.set_signal(TEMP_URI, Value::from(31));

    store
        .materialize_event(
            &event_at("me3", "weather.rain", instant("2026-09-08T02:00:00Z")),
            10,
        )
        .expect("materialize");
    let again = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 31.0)]),
            instant("2026-09-08T02:00:00Z") + chrono::Duration::seconds(1),
            10,
        )
        .expect("materialize");
    assert!(again.is_empty());
}

#[test]
fn top_level_any_of_mixed_does_not_fire_when_neither_satisfies() {
    let (store, _port) = top_level_mixed_store();
    top_level_any_of_mixed("tl-mix-4", &store);

    let runs = store
        .materialize_signal(
            DEVICE,
            &signals(&[(TEMP_URI, 20.0)]),
            instant("2026-09-08T02:00:00Z"),
            10,
        )
        .expect("materialize");
    assert!(runs.is_empty());
}

#[test]
fn top_level_any_of_with_time_window_fires_when_signal_and_window_both_satisfy() {
    let (store, _port) = top_level_mixed_store();
    top_level_any_of_with_time_window("tl-tw-1", &store);

    let within_window = instant("2026-09-08T22:30:00Z");
    let runs = store
        .materialize_signal(DEVICE, &window_signals(5.0, 0.0), within_window, 10)
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "tl-tw-1");
}

#[test]
fn top_level_any_of_with_time_window_does_not_fire_when_window_outside() {
    let (store, _port) = top_level_mixed_store();
    top_level_any_of_with_time_window("tl-tw-2", &store);

    // 02:00 UTC——在 [22:00, 当日末] 窗口外，且无信号满足。
    let runs = store
        .materialize_signal(
            DEVICE,
            &window_signals(0.0, 0.0),
            instant("2026-09-08T02:00:00Z"),
            10,
        )
        .expect("materialize");
    assert!(runs.is_empty());
}

// ---------- SqliteDrivingCycleMaterializationTest ----------

fn driving_cycle_store() -> SqliteTriggerStore {
    let conn = Connection::open_in_memory().expect("open in-memory db");
    SqliteTriggerStore::with_driving_cycle_service(
        conn,
        system_clock(),
        Some(Arc::new(InMemoryDrivingCycleService::new())),
    )
    .expect("open store")
}

fn cycle_event_task(
    store: &SqliteTriggerStore,
    trigger_id: &str,
    event_type: &str,
    once_per_cycle: bool,
    priority: i32,
) -> TriggerDefinition {
    create_task(
        store,
        trigger_id,
        DEVICE,
        event_leaf(event_type, once_per_cycle, priority),
        Utc::now(),
    )
}

fn cycle_all_of_task(
    store: &SqliteTriggerStore,
    trigger_id: &str,
    event_type: &str,
    once_per_cycle: bool,
) -> TriggerDefinition {
    let eight_pm = chrono::NaiveTime::from_hms_opt(20, 0, 0).unwrap();
    let condition = TriggerCondition::all_of(vec![
        window_leaf(eight_pm, None),
        event_leaf(event_type, once_per_cycle, 100),
    ])
    .expect("all-of");
    create_task(store, trigger_id, DEVICE, condition, Utc::now())
}

#[test]
fn first_driver_entered_in_cycle_creates_run() {
    let store = driving_cycle_store();
    cycle_event_task(&store, "t1", "driver.entered", true, 100);

    let runs = store
        .materialize_event(&event_at("e1", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].trigger_id(), "t1");
    assert_eq!(runs[0].status(), TriggerRunStatus::Accepted);
}

#[test]
fn second_driver_entered_in_same_cycle_does_not_duplicate() {
    let store = driving_cycle_store();
    cycle_event_task(&store, "t2", "driver.entered", true, 100);

    let first = store
        .materialize_event(&event_at("e1", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");
    // 同周期（无 driver.left），不同 eventId。
    let second = store
        .materialize_event(&event_at("e2", "driver.entered", at_shanghai("20:35")), 16)
        .expect("materialize");
    assert_eq!(first.len(), 1);
    assert!(second.is_empty());
}

#[test]
fn driving_started_within_same_cycle_does_not_duplicate_for_once_per_cycle_task() {
    let store = driving_cycle_store();
    cycle_event_task(&store, "t3", "driving.started", true, 100);

    // driver.entered 开周期（不匹配 driving.started 任务）。
    store
        .materialize_event(&event_at("e0", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");
    // 周期内首个 driving.started → 建 run。
    let first = store
        .materialize_event(&event_at("e1", "driving.started", at_shanghai("20:35")), 16)
        .expect("materialize");
    // 周期内第二个 driving.started → 周期键抑制。
    let second = store
        .materialize_event(&event_at("e2", "driving.started", at_shanghai("20:40")), 16)
        .expect("materialize");
    assert_eq!(first.len(), 1);
    assert!(second.is_empty());
}

#[test]
fn driver_left_closes_cycle_and_next_driver_entered_creates_fresh_run() {
    let store = driving_cycle_store();
    cycle_event_task(&store, "t4", "driver.entered", true, 100);

    let first = store
        .materialize_event(&event_at("e1", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");
    // 关周期。
    store
        .materialize_event(&event_at("e2", "driver.left", at_shanghai("21:00")), 16)
        .expect("materialize");
    // 下一个 driver.entered 开新周期 → 允许新 run。
    let second = store
        .materialize_event(&event_at("e3", "driver.entered", at_shanghai("22:00")), 16)
        .expect("materialize");
    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 1);
    assert_ne!(second[0].run_id(), first[0].run_id());
}

#[test]
fn once_per_cycle_false_falls_back_to_event_id_idempotency() {
    let store = driving_cycle_store();
    cycle_event_task(&store, "t5", "driver.entered", false, 100);

    // 开周期，首个事件建 run。
    let first = store
        .materialize_event(&event_at("e1", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");
    // 同周期不同 eventId → oncePerCycle=false 不用周期键 → 新 run。
    let second = store
        .materialize_event(&event_at("e2", "driver.entered", at_shanghai("20:35")), 16)
        .expect("materialize");
    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 1);
}

#[test]
fn once_per_cycle_true_with_no_cycle_service_falls_back_to_event_id_idempotency() {
    // 2 参构造 → drivingCycleService 缺 → 周期行为关闭。
    let conn = Connection::open_in_memory().expect("open in-memory db");
    let store = SqliteTriggerStore::with_clock(conn, system_clock()).expect("open store");
    create_task(
        &store,
        "t6",
        DEVICE,
        event_leaf("driver.entered", true, 100),
        Utc::now(),
    );

    // 同 eventId → event#eventId#triggerId 去重（无周期键）。
    let first = store
        .materialize_event(&event_at("e1", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");
    let second = store
        .materialize_event(&event_at("e1", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");
    assert_eq!(first.len(), 1);
    assert!(second.is_empty());
}

#[test]
fn all_of_task_with_once_per_cycle_event_respects_cycle_idempotency() {
    let store = driving_cycle_store();
    cycle_all_of_task(&store, "t7", "driver.entered", true);

    let first = store
        .materialize_event(&event_at("e1", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");
    // 同周期第二个 driver.entered（不同 eventId）——周期键去重生效。
    let second = store
        .materialize_event(&event_at("e2", "driver.entered", at_shanghai("20:35")), 16)
        .expect("materialize");
    assert_eq!(first.len(), 1);
    assert!(second.is_empty());
}

#[test]
fn all_of_task_with_once_per_cycle_resets_across_cycles() {
    let store = driving_cycle_store();
    cycle_all_of_task(&store, "t8", "driver.entered", true);

    let first = store
        .materialize_event(&event_at("e1", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");
    store
        .materialize_event(&event_at("e2", "driver.left", at_shanghai("21:00")), 16)
        .expect("materialize");
    let second = store
        .materialize_event(&event_at("e3", "driver.entered", at_shanghai("22:00")), 16)
        .expect("materialize");
    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 1);
    assert_ne!(second[0].run_id(), first[0].run_id());
}

#[test]
fn event_outside_time_window_in_all_of_does_not_consume_cycle_slot() {
    // AllOf 任务带时间窗守卫时，窗外事件不得消费周期槽位——否则窗内
    // 的正当事件会被静默丢弃。
    let store = driving_cycle_store();
    cycle_all_of_task(&store, "t9", "driver.entered", true);

    // 19:59——20:00 窗口外。AllOf 不匹配 → 不建 run。
    let outside = store
        .materialize_event(&event_at("e1", "driver.entered", at_shanghai("19:59")), 16)
        .expect("materialize");
    // 20:30——窗口内。仍应建 run（槽位未被消费）。
    let inside = store
        .materialize_event(&event_at("e2", "driver.entered", at_shanghai("20:30")), 16)
        .expect("materialize");
    assert!(outside.is_empty());
    assert_eq!(inside.len(), 1);
}
