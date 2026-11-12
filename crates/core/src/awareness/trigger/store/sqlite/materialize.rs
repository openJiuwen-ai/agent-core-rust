//! 事件/信号物化（Java `SqliteTriggerStore` 的 `materializeEvent` /
//! `materializeSignal` / `requiredSignalUris` /
//! `reevaluateExpiredOccurrences` 及其全部私有协作者）。
//!
//! 四条物化路径（Java 注释口径）：
//!
//! - **事件 Path 1**（legacy 单事件）：顶层 `EventCondition`，或 AllOf 恰含
//!   一个 `EventCondition` + `TimeWindowCondition` 守卫——逐事件幂等键
//!   `event#{eventId}#{triggerId}`（`oncePerDrivingCycle` 且周期开着时换
//!   `cycle#{cycleId}#{triggerId}`）；
//! - **事件 Path 2**（N 事件复合）：AllOf/AnyOf 含 ≥2 或嵌套的
//!   `EventCondition` 叶——经共享求值器 + `AggregateEdgeState` 施加整
//!   表达式边沿；
//! - **信号 Path 1**（顶层信号阈值）：`SignalEdgeState` 的 EDGE/PERIODIC
//!   语义，幂等键 `signal#{triggerId}#{signalUri}#{observedAtMs}`；
//! - **信号 Path 2/3**（纯信号 / 混合 event+signal 复合）：共享求值器 +
//!   聚合边沿，幂等键 `composite#{triggerId}#{revision}#{observedAtMs}`。
//!
//! Java 死代码不移植：`matchEvent` 的 signalGuards 恒为空列表（信号守卫
//! 已并入复合路径），`batchQuerySignalsForComposite` 缺值分支是空语句。
//!
//! 重启抑制（`shouldSuppressRestartFirstFire`）：启动快照里已有的复合
//! 任务，重启后首个已 TRUE 的快照只建基线不触发；观察到 FALSE/UNKNOWN
//! 后标记 primed，下一次上升沿正常触发。

use chrono::{DateTime, Utc};
use serde_json::Value;
use std::collections::HashMap;

use crate::awareness::errors::{AwarenessError, TriggerStoreError};
use crate::awareness::information::{
    EventCapability, EventSemanticKind, InformationCapability, InformationEvent, QueryRequest,
};
use crate::awareness::trigger::composite::{ConditionFactSet, Truth};
use crate::awareness::trigger::model::{
    AggregateExecutionPolicy, TriggerCondition, TriggerDefinition, TriggerRun,
};

use super::codec::SqliteCodec;
use super::store::{
    backend, composite_occurrence_key, event_occurrence_key, list_all_enabled_definitions,
    read_run_by_occurrence_key, signal_occurrence_key, try_insert_occurrence_run,
    SqliteTriggerStore, StoreInner, OCCURRENCE_SEPARATOR, SELECT_ALL_TRIGGER_IDS,
};

// ---------- 内存运行态 ----------

/// 一个 N 事件 / 混合复合任务的运行态（Java 内部类 `CompositeEventRuntime`）。
/// 键 `triggerId#revision#deviceId`；重启即失，构造器经信号查询重建基线。
#[derive(Debug, Default)]
pub(super) struct CompositeEventRuntime {
    states: HashMap<String, StateEntry>,
    occurrences: HashMap<String, OccurrenceEntry>,
    signals: HashMap<String, SignalEntry>,
}

#[derive(Debug)]
struct StateEntry {
    value: Value,
    observed_at: DateTime<Utc>,
}

#[derive(Debug)]
struct OccurrenceEntry {
    event_id: String,
    occurred_at: DateTime<Utc>,
    subject: Option<String>,
    attributes: HashMap<String, Value>,
}

#[derive(Debug)]
struct SignalEntry {
    value: f64,
    observed_at: DateTime<Utc>,
    fresh: bool,
}

impl CompositeEventRuntime {
    fn has_occurrences(&self) -> bool {
        !self.occurrences.is_empty()
    }
}

// ---------- 构造期步骤 ----------

/// Java `snapshotDefinitionsAtStartup`。
pub(super) fn snapshot_definitions_at_startup(
    inner: &mut StoreInner,
) -> Result<(), TriggerStoreError> {
    let mut ids = Vec::new();
    {
        let mut stmt = inner
            .connection
            .prepare(SELECT_ALL_TRIGGER_IDS)
            .map_err(|err| backend("failed to snapshot definitions at startup", err))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|err| backend("failed to snapshot definitions at startup", err))?;
        for id in rows {
            ids.push(id.map_err(|err| backend("failed to snapshot definitions at startup", err))?);
        }
    }
    inner.definitions_at_startup = ids.into_iter().collect();
    Ok(())
}

/// Java `buildCompositeEventBaselines`——为启动即存在的 N 事件复合批量
/// 查询 `stateSignalUri` 集，把查得的信号值映射为 state 事实（只建基线，
/// 不发边沿；重启首触发抑制接管首个 TRUE 快照）。
pub(super) fn build_composite_event_baselines(
    store: &SqliteTriggerStore,
) -> Result<(), AwarenessError> {
    let Some(port) = &store.information_center_port else {
        return Ok(());
    };
    let mut inner = store.lock();
    let cap = capability_or_empty(store, &mut inner);
    if cap.event_capabilities().is_empty() {
        return Ok(());
    }
    let definitions = list_all_enabled_definitions(&inner.connection)?;
    for def in &definitions {
        let Some(composite) = composite_event_plan(def) else {
            continue;
        };
        let mut uris: Vec<String> = Vec::new();
        let mut caps_by_uri: HashMap<String, Vec<&EventCapability>> = HashMap::new();
        let mut event_leaves = Vec::new();
        collect_event_leaves(composite, &mut event_leaves);
        for leaf in &event_leaves {
            let event = as_event(leaf).expect("event leaf");
            if let Some(leaf_cap) = cap.event_capabilities().get(event.event_type) {
                if let Some(uri) = leaf_cap.state_signal_uri() {
                    if !uris.iter().any(|u| u == uri) {
                        uris.push(uri.to_owned());
                    }
                    caps_by_uri
                        .entry(uri.to_owned())
                        .or_default()
                        .push(leaf_cap);
                }
            }
        }
        if uris.is_empty() {
            continue;
        }
        let request = QueryRequest::new(
            Some(uuid::Uuid::new_v4().to_string()),
            def.device_id(),
            uris.clone(),
        )?;
        let result = match port.query(request) {
            Ok(result) => result,
            Err(err) => {
                log::warn!(
                    "composite event baseline query failed for trigger={}: {err}",
                    def.trigger_id()
                );
                continue;
            }
        };
        let observed_at = *result.observed_at();
        let runtime_key = composite_event_runtime_key(def);
        let rt = inner
            .composite_event_runtimes
            .entry(runtime_key)
            .or_default();
        for uri in &uris {
            let Some(raw) = result.values().get(uri) else {
                continue;
            };
            for ec_cap in caps_by_uri.get(uri).into_iter().flatten() {
                // Java：查询值与 stateSignalValue 匹配 → 落 stateValue 事实。
                let (Some(state_key), Some(signal_value), Some(state_value)) = (
                    ec_cap.state_key(),
                    ec_cap.state_signal_value(),
                    ec_cap.state_value(),
                ) else {
                    continue;
                };
                if scalar_equals(raw, signal_value) {
                    rt.states.insert(
                        state_key.to_owned(),
                        StateEntry {
                            value: state_value.clone(),
                            observed_at,
                        },
                    );
                }
            }
        }
    }
    Ok(())
}

/// Java `reevaluateExpiredOccurrences`——occurrence 事实过能力窗后重臂
/// 整表达式边沿（不产生 run，恒返回空表）。
pub(super) fn reevaluate_expired_occurrences(
    store: &SqliteTriggerStore,
    inner: &mut StoreInner,
    now: DateTime<Utc>,
) -> Result<Vec<TriggerRun>, AwarenessError> {
    if inner.composite_event_runtimes.is_empty() {
        return Ok(Vec::new());
    }
    let cap = capability_or_empty(store, inner);
    let definitions = list_all_enabled_definitions(&inner.connection)?;
    for def in &definitions {
        let Some(composite) = composite_event_plan(def) else {
            continue;
        };
        let runtime_key = composite_event_runtime_key(def);
        let Some(rt) = inner.composite_event_runtimes.get(&runtime_key) else {
            continue;
        };
        if !rt.has_occurrences() {
            continue;
        }
        let mut any_expired = false;
        for (event_type, entry) in &rt.occurrences {
            let Some(ec_cap) = cap.event_capabilities().get(event_type) else {
                continue;
            };
            let Some(window_ms) = ec_cap.occurrence_window_ms() else {
                continue;
            };
            let expires_at = entry.occurred_at + chrono::Duration::milliseconds(window_ms);
            if now >= expires_at {
                any_expired = true;
                break;
            }
        }
        if !any_expired {
            continue;
        }
        let eval_key = composite_eval_key(def);
        let facts = build_composite_fact_set(rt, now);
        let truth = store
            .composite_evaluator
            .evaluate_any(composite, &cap, &facts)?
            .truth();
        if let Some(state) = &store.aggregate_edge_state {
            state.should_fire(&eval_key, truth, now, &execution_policy_of(composite));
        }
    }
    Ok(Vec::new())
}

// ---------- materializeEvent ----------

/// 事件路径的可触发匹配（Java record `EventFireable`；definition 以候选
/// 列表下标承载）。
struct EventFireable {
    def_index: usize,
    occurrence_key: String,
    priority: i32,
}

/// Path 1 匹配结果（Java record `EventMatch`——只保留调用方需要的两个字段）。
struct EventMatch {
    once_per_cycle: bool,
    priority: i32,
}

pub(super) fn materialize_event(
    store: &SqliteTriggerStore,
    inner: &mut StoreInner,
    event: &InformationEvent,
    limit: usize,
) -> Result<Vec<TriggerRun>, AwarenessError> {
    let now_ms = store.clock.now().timestamp_millis();
    // 周期服务先于匹配咨询：driver.entered 既开新周期又参与任务求值。
    let cycle_id = store
        .driving_cycle_service
        .as_ref()
        .and_then(|svc| svc.on_event(event));
    let candidates = list_all_enabled_definitions(&inner.connection)?;
    let mut fireable: Vec<EventFireable> = Vec::new();
    for (def_index, def) in candidates.iter().enumerate() {
        // Path 1：legacy 单事件匹配（顶层 EventCondition，或 AllOf 恰一个
        // EventCondition + TimeWindow 守卫）。
        if let Some(m) = match_event(def, event) {
            let key = occurrence_key_for(def, &m, event, cycle_id.as_deref());
            fireable.push(EventFireable {
                def_index,
                occurrence_key: key,
                priority: m.priority,
            });
            continue;
        }
        // Path 2：N 事件 AllOf/AnyOf——经共享求值器与 AggregateEdgeState。
        if let Some(cf) = match_composite_event(store, inner, def, event, cycle_id.as_deref())? {
            fireable.push(EventFireable {
                def_index,
                occurrence_key: cf.occurrence_key,
                priority: cf.min_priority,
            });
        }
    }
    fireable.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then(
                created_at_of(&candidates[a.def_index])
                    .cmp(&created_at_of(&candidates[b.def_index])),
            )
            .then(
                candidates[a.def_index]
                    .trigger_id()
                    .cmp(candidates[b.def_index].trigger_id()),
            )
    });
    let effective_limit = limit.max(1);
    let mut created = Vec::new();
    for f in fireable {
        if created.len() >= effective_limit {
            break;
        }
        let def = &candidates[f.def_index];
        let action_data = SqliteCodec::encode_action(def.action())?;
        let inserted = try_insert_occurrence_run(
            &inner.connection,
            def,
            &action_data,
            &f.occurrence_key,
            now_ms,
            now_ms,
        )
        .map_err(|err| {
            backend(
                &format!("failed to materialize event run for {}", def.trigger_id()),
                err,
            )
        })?;
        if inserted {
            created.push(
                read_run_by_occurrence_key(&inner.connection, &f.occurrence_key)?.ok_or_else(
                    || {
                        AwarenessError::from(TriggerStoreError::Backend(format!(
                            "event occurrence {} was not persisted",
                            f.occurrence_key
                        )))
                    },
                )?,
            );
        }
        log::info!(
            "[store] materializeEvent event={} trigger={} inserted={}",
            event.event_id(),
            def.trigger_id(),
            inserted
        );
    }
    Ok(created)
}

/// Java `matchEvent`——Path 1 单事件匹配。signalGuards 恒空的死循环不
/// 移植（信号守卫在复合路径处理，见模块文档）。
fn match_event(def: &TriggerDefinition, event: &InformationEvent) -> Option<EventMatch> {
    let condition = def.condition();
    let (event_leaf, time_guards): (&TriggerCondition, Vec<&TriggerCondition>) = match condition {
        TriggerCondition::Event { .. } => (condition, Vec::new()),
        TriggerCondition::AllOf { conditions, .. } => {
            let mut found: Option<&TriggerCondition> = None;
            let mut windows = Vec::new();
            for child in conditions {
                if as_event(child).is_some() {
                    if found.is_some() {
                        // Validator 在创建期已拒绝该形状；此处防御性跳过。
                        return None;
                    }
                    found = Some(child);
                } else if matches!(child, TriggerCondition::TimeWindow { .. }) {
                    windows.push(child);
                }
            }
            let found = found?;
            // 混合 event+signal 复合（信号叶在 AllOf 直挂或嵌在 AnyOf 内）
            // 由 matchCompositeEvent 经共享求值器处理；不在此匹配，两个
            // 入口共享同一整表达式边沿。
            let mut signals = Vec::new();
            collect_signal_leaves(condition, &mut signals);
            if !signals.is_empty() {
                return None;
            }
            (found, windows)
        }
        _ => return None,
    };
    let event_cond = as_event(event_leaf).expect("event leaf");
    if event_cond.event_type != event.event_type() {
        return None;
    }
    if let Some(subject) = event_cond.subject.filter(|s| !s.trim().is_empty()) {
        if event.subject() != Some(subject) {
            return None;
        }
    }
    if !event_cond.attributes.is_empty()
        && !attributes_match(event_cond.attributes, event.attributes())
    {
        return None;
    }
    // Java：occurredAt 为 null 时回退墙钟——Rust 字段非 Option，恒有值。
    let when = *event.occurred_at();
    for guard in time_guards {
        if guard.is_within_time_window(&when) != Some(true) {
            return None;
        }
    }
    Some(EventMatch {
        once_per_cycle: event_cond.once_per_driving_cycle,
        priority: event_cond.priority,
    })
}

/// Java `occurrenceKeyFor`——oncePerDrivingCycle 且周期开着 → 周期键；
/// 否则逐事件幂等键。
fn occurrence_key_for(
    def: &TriggerDefinition,
    m: &EventMatch,
    event: &InformationEvent,
    cycle_id: Option<&str>,
) -> String {
    if m.once_per_cycle {
        if let Some(cycle_id) = cycle_id {
            return format!(
                "cycle{OCCURRENCE_SEPARATOR}{cycle_id}{OCCURRENCE_SEPARATOR}{}",
                def.trigger_id()
            );
        }
    }
    event_occurrence_key(event.event_id(), def.trigger_id())
}

/// Path 2 匹配结果（Java record `CompositeEventFire`）。
struct CompositeEventFire {
    occurrence_key: String,
    min_priority: i32,
}

/// Java `matchCompositeEvent`——N 事件 / 混合复合的共享求值器路径。
fn match_composite_event(
    store: &SqliteTriggerStore,
    inner: &mut StoreInner,
    def: &TriggerDefinition,
    event: &InformationEvent,
    cycle_id: Option<&str>,
) -> Result<Option<CompositeEventFire>, AwarenessError> {
    if def.device_id() != event.device_id() {
        return Ok(None);
    }
    let Some(composite) = composite_event_plan(def) else {
        return Ok(None);
    };
    let cap = capability_or_empty(store, inner);
    let Some(event_cap) = cap.event_capabilities().get(event.event_type()) else {
        return Ok(None);
    };
    if !event_relevant_to_composite(event, event_cap, composite, &cap) {
        return Ok(None);
    }
    let runtime_key = composite_event_runtime_key(def);
    let rt = inner
        .composite_event_runtimes
        .entry(runtime_key)
        .or_default();
    update_runtime_from_event(rt, event, event_cap, composite, &cap);
    // 混合复合：事件到达时批量查询全部信号叶，求值器看到完整事实集。
    batch_query_signals_for_composite(store, def, composite, rt)?;
    let eval_at = *event.occurred_at();
    let eval_key = composite_eval_key(def);
    let facts = build_composite_fact_set(rt, eval_at);
    let truth = store
        .composite_evaluator
        .evaluate_any(composite, &cap, &facts)?
        .truth();
    let should_fire = store.aggregate_edge_state.as_ref().is_some_and(|state| {
        state.should_fire(&eval_key, truth, eval_at, &execution_policy_of(composite))
    });
    log::info!(
        "[store] matchCompositeEvent trigger={} event={} truth={:?} should_fire={}",
        def.trigger_id(),
        event.event_type(),
        truth,
        should_fire
    );
    if !should_fire {
        mark_restart_primed_if_applicable(inner, def, &eval_key, truth);
        return Ok(None);
    }
    if should_suppress_restart_first_fire(inner, def, &eval_key, truth) {
        return Ok(None);
    }
    let key = composite_event_occurrence_key(composite, def, cycle_id, eval_at);
    let min_priority = min_event_priority(composite);
    Ok(Some(CompositeEventFire {
        occurrence_key: key,
        min_priority,
    }))
}

/// Java `batchQuerySignalsForComposite`——事件到达时单次批量查询全部
/// 可达信号叶。查询错误与缺失值记为不落事实（求值器解 UNKNOWN）。
fn batch_query_signals_for_composite(
    store: &SqliteTriggerStore,
    def: &TriggerDefinition,
    composite: &TriggerCondition,
    rt: &mut CompositeEventRuntime,
) -> Result<(), AwarenessError> {
    let Some(port) = &store.information_center_port else {
        return Ok(());
    };
    let mut signals = Vec::new();
    collect_signal_leaves(composite, &mut signals);
    let mut uris: Vec<String> = Vec::new();
    for signal in &signals {
        let uri = signal_uri_of(signal);
        if !uris.iter().any(|u| u == uri) {
            uris.push(uri.to_owned());
        }
    }
    if uris.is_empty() {
        return Ok(());
    }
    let request = QueryRequest::new(
        Some(uuid::Uuid::new_v4().to_string()),
        def.device_id(),
        uris.clone(),
    )?;
    let result = match port.query(request) {
        Ok(result) => result,
        Err(err) => {
            log::warn!(
                "composite signal batch query failed for trigger={}: {err}",
                def.trigger_id()
            );
            return Ok(());
        }
    };
    let observed_at = *result.observed_at();
    for uri in &uris {
        let raw = result.values().get(uri);
        let Some(value) = raw.and_then(to_double) else {
            // Java 的缺值分支是空语句（只留注释）——无操作。
            continue;
        };
        let fresh = raw.is_some() && !result.errors().contains_key(uri);
        let existing = rt.signals.get(uri);
        // 保留信号轮询带来的更新鲜事实：事件时的批量查询不得用过期
        // 快照覆盖更新读数。
        if existing.is_none_or(|e| e.observed_at <= observed_at) {
            rt.signals.insert(
                uri.clone(),
                SignalEntry {
                    value,
                    observed_at,
                    fresh,
                },
            );
        }
    }
    Ok(())
}

/// Java `eventRelevantToComposite`——STATE_TRANSITION 按 stateKey 关联
/// （weather.clear 可使共享 outside.weather 的 weather.rain 叶失效）；
/// OCCURRENCE 按 eventType 直配。
fn event_relevant_to_composite(
    event: &InformationEvent,
    event_cap: &EventCapability,
    composite: &TriggerCondition,
    cap: &InformationCapability,
) -> bool {
    let mut event_leaves = Vec::new();
    collect_event_leaves(composite, &mut event_leaves);
    if event_cap.kind() == EventSemanticKind::StateTransition {
        let Some(state_key) = event_cap.state_key() else {
            return false;
        };
        return event_leaves.iter().any(|leaf| {
            let event = as_event(leaf).expect("event leaf");
            cap.event_capabilities()
                .get(event.event_type)
                .and_then(|leaf_cap| leaf_cap.state_key())
                .is_some_and(|k| k == state_key)
        });
    }
    event_leaves
        .iter()
        .any(|leaf| as_event(leaf).expect("event leaf").event_type == event.event_type())
}

/// Java `updateRuntimeFromEvent`——STATE_TRANSITION 的 subject/attributes
/// 过滤只在事件类型与叶直配时施加；乱序（更旧 occurredAt）不覆盖新状态。
/// OCCURRENCE 按 eventId 去重并拒绝过期。
fn update_runtime_from_event(
    rt: &mut CompositeEventRuntime,
    event: &InformationEvent,
    event_cap: &EventCapability,
    composite: &TriggerCondition,
    cap: &InformationCapability,
) {
    if event_cap.kind() == EventSemanticKind::StateTransition {
        let state_key = event_cap
            .state_key()
            .expect("state capability has a state key");
        let matching_leaf = find_leaf_for_state_key(composite, cap, state_key);
        if let Some(leaf) = matching_leaf {
            let event_leaf = as_event(leaf).expect("event leaf");
            if event_leaf.event_type == event.event_type()
                && !event_subject_matches(event_leaf, event)
            {
                return;
            }
        }
        if let Some(existing) = rt.states.get(state_key) {
            if *event.occurred_at() < existing.observed_at {
                return;
            }
        }
        rt.states.insert(
            state_key.to_owned(),
            StateEntry {
                value: event_cap
                    .state_value()
                    .expect("state capability has a state value")
                    .clone(),
                observed_at: *event.occurred_at(),
            },
        );
    } else {
        let event_type = event.event_type();
        let Some(matching_leaf) = find_leaf_for_event_type(composite, event_type) else {
            return;
        };
        if !event_subject_matches(as_event(matching_leaf).expect("event leaf"), event) {
            return;
        }
        if let Some(existing) = rt.occurrences.get(event_type) {
            if existing.event_id == event.event_id() {
                return;
            }
            if *event.occurred_at() < existing.occurred_at {
                return;
            }
        }
        rt.occurrences.insert(
            event_type.to_owned(),
            OccurrenceEntry {
                event_id: event.event_id().to_owned(),
                occurred_at: *event.occurred_at(),
                subject: event.subject().map(str::to_owned),
                attributes: event.attributes().clone(),
            },
        );
    }
}

fn find_leaf_for_state_key<'a>(
    composite: &'a TriggerCondition,
    cap: &InformationCapability,
    state_key: &str,
) -> Option<&'a TriggerCondition> {
    let mut event_leaves = Vec::new();
    collect_event_leaves(composite, &mut event_leaves);
    event_leaves.into_iter().find(|leaf| {
        let event = as_event(leaf).expect("event leaf");
        cap.event_capabilities()
            .get(event.event_type)
            .and_then(|leaf_cap| leaf_cap.state_key())
            .is_some_and(|k| k == state_key)
    })
}

fn find_leaf_for_event_type<'a>(
    composite: &'a TriggerCondition,
    event_type: &str,
) -> Option<&'a TriggerCondition> {
    let mut event_leaves = Vec::new();
    collect_event_leaves(composite, &mut event_leaves);
    event_leaves
        .into_iter()
        .find(|leaf| as_event(leaf).expect("event leaf").event_type == event_type)
}

/// Java `eventSubjectMatches`。
fn event_subject_matches(leaf: EventView<'_>, event: &InformationEvent) -> bool {
    if leaf.subject.is_some_and(|s| !s.trim().is_empty()) && event.subject() != leaf.subject {
        return false;
    }
    if !leaf.attributes.is_empty() && !attributes_match(leaf.attributes, event.attributes()) {
        return false;
    }
    true
}

/// Java `buildCompositeFactSet`（composite 形参在 Java 侧未被使用，省）。
fn build_composite_fact_set(
    rt: &CompositeEventRuntime,
    eval_at: DateTime<Utc>,
) -> ConditionFactSet {
    let mut builder = ConditionFactSet::builder(eval_at);
    for (key, entry) in &rt.states {
        builder = builder.state(key, entry.value.clone(), entry.observed_at);
    }
    for (event_type, entry) in &rt.occurrences {
        builder = builder.occurrence(
            event_type,
            &entry.event_id,
            entry.occurred_at,
            entry.subject.as_deref(),
            entry.attributes.clone(),
        );
    }
    for (uri, entry) in &rt.signals {
        builder = builder.signal(uri, entry.value, entry.observed_at, entry.fresh);
    }
    builder.build()
}

/// Java `compositeEventOccurrenceKey`——任一事件叶声明 oncePerDrivingCycle
/// 且周期开着 → 周期键；否则 composite-event 键。
fn composite_event_occurrence_key(
    composite: &TriggerCondition,
    def: &TriggerDefinition,
    cycle_id: Option<&str>,
    eval_at: DateTime<Utc>,
) -> String {
    let mut event_leaves = Vec::new();
    collect_event_leaves(composite, &mut event_leaves);
    let once_per_cycle = event_leaves
        .iter()
        .any(|leaf| as_event(leaf).expect("event leaf").once_per_driving_cycle);
    if once_per_cycle {
        if let Some(cycle_id) = cycle_id {
            return format!(
                "cycle{OCCURRENCE_SEPARATOR}{cycle_id}{OCCURRENCE_SEPARATOR}{}",
                def.trigger_id()
            );
        }
    }
    format!(
        "composite-event{OCCURRENCE_SEPARATOR}{}{OCCURRENCE_SEPARATOR}{}{OCCURRENCE_SEPARATOR}{}",
        def.trigger_id(),
        def.revision(),
        eval_at.timestamp_millis()
    )
}

/// Java `minEventPriority`——事件叶 priority 最小值；无事件叶 → 100。
fn min_event_priority(composite: &TriggerCondition) -> i32 {
    let mut event_leaves = Vec::new();
    collect_event_leaves(composite, &mut event_leaves);
    let mut min = i32::MAX;
    for leaf in &event_leaves {
        let priority = as_event(leaf).expect("event leaf").priority;
        if priority < min {
            min = priority;
        }
    }
    if min == i32::MAX {
        100
    } else {
        min
    }
}

// ---------- materializeSignal ----------

/// 信号路径的可触发匹配（Java record `FireableMatch`；signalUri 只进日志）。
struct SignalFireable {
    def_index: usize,
    occurrence_key: String,
    signal_uri: String,
}

pub(super) fn materialize_signal(
    store: &SqliteTriggerStore,
    inner: &mut StoreInner,
    device_id: &str,
    signal_values: &HashMap<String, Value>,
    observed_at: DateTime<Utc>,
    limit: usize,
) -> Result<Vec<TriggerRun>, AwarenessError> {
    let now_ms = observed_at.timestamp_millis();
    let candidates = list_all_enabled_definitions(&inner.connection)?;
    let mut fireable: Vec<SignalFireable> = Vec::new();
    for (def_index, def) in candidates.iter().enumerate() {
        if def.device_id() != device_id {
            continue;
        }
        // Path 1：顶层 SignalThreshold——legacy 单信号边沿状态 + 逐叶时序字段。
        if let Some(signal) = as_signal(def.condition()) {
            let currently_true = signal_condition_holds(def, signal, signal_values, observed_at);
            if let Some(edge_state) = &store.signal_edge_state {
                if !edge_state.should_fire(
                    def.trigger_id(),
                    currently_true,
                    observed_at,
                    def.condition(),
                ) {
                    continue;
                }
            } else if !currently_true {
                continue;
            }
            if currently_true {
                let key = signal_occurrence_key(def.trigger_id(), signal.signal_uri, now_ms);
                fireable.push(SignalFireable {
                    def_index,
                    occurrence_key: key,
                    signal_uri: signal.signal_uri.to_owned(),
                });
            }
            continue;
        }
        // Path 2：纯信号复合（AllOf / 顶层 AnyOf，无事件叶）——共享求值器
        // + AggregateEdgeState 施加整表达式边沿/冷却。
        if let Some(composite) = composite_signal_plan(def) {
            let eval_key = composite_eval_key(def);
            let truth = evaluate_composite_signal_truth(
                store,
                inner,
                composite,
                signal_values,
                observed_at,
            )?;
            let should_fire = store.aggregate_edge_state.as_ref().is_some_and(|state| {
                state.should_fire(
                    &eval_key,
                    truth,
                    observed_at,
                    &execution_policy_of(composite),
                )
            });
            if should_fire {
                if should_suppress_restart_first_fire(inner, def, &eval_key, truth) {
                    continue;
                }
                let key = composite_occurrence_key(def.trigger_id(), def.revision(), now_ms);
                fireable.push(SignalFireable {
                    def_index,
                    occurrence_key: key,
                    signal_uri: "composite".to_owned(),
                });
            } else {
                mark_restart_primed_if_applicable(inner, def, &eval_key, truth);
            }
            continue;
        }
        // Path 3：混合 event+signal 复合——轮询快照写入共享运行态跟踪器
        //（与事件路径同键），对既有事件事实重求值；两路径共享同一 evalKey，
        // 整表达式边沿无论由哪个输入完成都恰好触发一次。
        if let Some(mixed_plan) = composite_mixed_signal_plan(def) {
            let eval_key = composite_eval_key(def);
            let runtime_key = composite_event_runtime_key(def);
            let cap = capability_or_empty(store, inner);
            let rt = inner
                .composite_event_runtimes
                .entry(runtime_key)
                .or_default();
            update_runtime_signals(rt, mixed_plan, signal_values, observed_at);
            let facts = build_composite_fact_set(rt, observed_at);
            let truth = store
                .composite_evaluator
                .evaluate_any(mixed_plan, &cap, &facts)?
                .truth();
            let should_fire = store.aggregate_edge_state.as_ref().is_some_and(|state| {
                state.should_fire(
                    &eval_key,
                    truth,
                    observed_at,
                    &execution_policy_of(mixed_plan),
                )
            });
            log::info!(
                "[store] materializeSignal mixed trigger={} truth={:?} should_fire={}",
                def.trigger_id(),
                truth,
                should_fire
            );
            if should_fire {
                if should_suppress_restart_first_fire(inner, def, &eval_key, truth) {
                    continue;
                }
                let key = composite_occurrence_key(def.trigger_id(), def.revision(), now_ms);
                fireable.push(SignalFireable {
                    def_index,
                    occurrence_key: key,
                    signal_uri: "mixed".to_owned(),
                });
            } else {
                mark_restart_primed_if_applicable(inner, def, &eval_key, truth);
            }
        }
    }
    fireable.sort_by(|a, b| {
        created_at_of(&candidates[a.def_index])
            .cmp(&created_at_of(&candidates[b.def_index]))
            .then(
                candidates[a.def_index]
                    .trigger_id()
                    .cmp(candidates[b.def_index].trigger_id()),
            )
    });
    let effective_limit = limit.max(1);
    let mut created = Vec::new();
    for f in fireable {
        if created.len() >= effective_limit {
            break;
        }
        let def = &candidates[f.def_index];
        let action_data = SqliteCodec::encode_action(def.action())?;
        let inserted = try_insert_occurrence_run(
            &inner.connection,
            def,
            &action_data,
            &f.occurrence_key,
            now_ms,
            now_ms,
        )
        .map_err(|err| {
            backend(
                &format!("failed to materialize signal run for {}", def.trigger_id()),
                err,
            )
        })?;
        if inserted {
            created.push(
                read_run_by_occurrence_key(&inner.connection, &f.occurrence_key)?.ok_or_else(
                    || {
                        AwarenessError::from(TriggerStoreError::Backend(format!(
                            "signal occurrence {} was not persisted",
                            f.occurrence_key
                        )))
                    },
                )?,
            );
        }
        log::info!(
            "[store] materializeSignal trigger={} source={} inserted={}",
            def.trigger_id(),
            f.signal_uri,
            inserted
        );
    }
    Ok(created)
}

/// Java `signalConditionHolds`——阈值求值 + AllOf 内 TimeWindow 守卫。
fn signal_condition_holds(
    def: &TriggerDefinition,
    signal: SignalView<'_>,
    signal_values: &HashMap<String, Value>,
    observed_at: DateTime<Utc>,
) -> bool {
    let Some(value) = signal_values.get(signal.signal_uri).and_then(to_double) else {
        return false;
    };
    if def.condition().evaluate_signal_threshold(value) != Some(true) {
        return false;
    }
    if let TriggerCondition::AllOf { conditions, .. } = def.condition() {
        for child in conditions {
            if child.is_within_time_window(&observed_at) == Some(false) {
                return false;
            }
        }
    }
    true
}

/// Java `updateRuntimeSignals`——轮询快照写入运行态：只存复合信号叶出现的
/// URI；缺失/非数值移除既有事实（求值器解 UNKNOWN）。
fn update_runtime_signals(
    rt: &mut CompositeEventRuntime,
    composite: &TriggerCondition,
    signal_values: &HashMap<String, Value>,
    observed_at: DateTime<Utc>,
) {
    let mut signals = Vec::new();
    collect_signal_leaves(composite, &mut signals);
    for signal in signals {
        let uri = signal_uri_of(signal);
        if let Some(value) = signal_values.get(uri).and_then(to_double) {
            rt.signals.insert(
                uri.to_owned(),
                SignalEntry {
                    value,
                    observed_at,
                    fresh: true,
                },
            );
        } else {
            rt.signals.remove(uri);
        }
    }
}

/// Java `evaluateCompositeSignalTruth`——纯信号复合在轮询读数上的求值：
/// 轮询出现的信号记为新鲜事实，缺失则不记（求值器解 UNKNOWN）。
fn evaluate_composite_signal_truth(
    store: &SqliteTriggerStore,
    inner: &mut StoreInner,
    condition: &TriggerCondition,
    signal_values: &HashMap<String, Value>,
    observed_at: DateTime<Utc>,
) -> Result<Truth, AwarenessError> {
    let mut builder = ConditionFactSet::builder(observed_at);
    let mut signals = Vec::new();
    collect_signal_leaves(condition, &mut signals);
    for signal in signals {
        let uri = signal_uri_of(signal);
        if let Some(value) = signal_values.get(uri).and_then(to_double) {
            builder = builder.signal(uri, value, observed_at, true);
        }
    }
    let cap = capability_or_empty(store, inner);
    Ok(store
        .composite_evaluator
        .evaluate_any(condition, &cap, &builder.build())?
        .truth())
}

// ---------- requiredSignalUris ----------

/// Java `requiredSignalUris`——轮询源要查询的 URI 全集。
pub(super) fn required_signal_uris(
    inner: &StoreInner,
    device_id: &str,
) -> Result<std::collections::HashSet<String>, AwarenessError> {
    let mut uris: Vec<String> = Vec::new();
    for def in list_all_enabled_definitions(&inner.connection)? {
        if def.device_id() != device_id {
            continue;
        }
        collect_required_signal_uris(def.condition(), &mut uris);
    }
    Ok(uris.into_iter().collect())
}

/// Java `collectRequiredSignalUris`——顶层信号叶贡献 URI；纯信号 AllOf
/// 贡献每个可达信号叶；带直挂事件叶的 AllOf 的**直挂**信号叶是事件时
/// 守卫（按需查询、不轮询），但 AnyOf 内嵌信号叶仍轮询（OR 语义需要
/// 每次轮询解析真值）；顶层 AnyOf 贡献直挂信号叶。
fn collect_required_signal_uris(condition: &TriggerCondition, uris: &mut Vec<String>) {
    match condition {
        TriggerCondition::SignalThreshold { .. } => {
            push_unique(uris, signal_uri_of(condition));
        }
        TriggerCondition::AllOf { conditions, .. } => {
            let has_direct_event = conditions.iter().any(|leaf| as_event(leaf).is_some());
            for leaf in conditions {
                match leaf {
                    TriggerCondition::SignalThreshold { .. } => {
                        if !has_direct_event {
                            push_unique(uris, signal_uri_of(leaf));
                        }
                    }
                    TriggerCondition::AnyOf { .. } => {
                        let mut nested = Vec::new();
                        collect_signal_leaves(leaf, &mut nested);
                        for signal in nested {
                            push_unique(uris, signal_uri_of(signal));
                        }
                    }
                    _ => {}
                }
            }
        }
        TriggerCondition::AnyOf { conditions, .. } => {
            for leaf in conditions {
                if matches!(leaf, TriggerCondition::SignalThreshold { .. }) {
                    push_unique(uris, signal_uri_of(leaf));
                }
            }
        }
        _ => {}
    }
}

fn push_unique(uris: &mut Vec<String>, uri: &str) {
    if !uris.iter().any(|u| u == uri) {
        uris.push(uri.to_owned());
    }
}

// ---------- 复合计划识别 ----------

/// Java `compositeEventPlan`——事件驱动的复合（AllOf/AnyOf 且可达事件叶
/// 非空）；单事件 AllOf + TimeWindow 守卫留在 legacy 即时匹配路径。
fn composite_event_plan(def: &TriggerDefinition) -> Option<&TriggerCondition> {
    match def.condition() {
        TriggerCondition::AllOf { .. } | TriggerCondition::AnyOf { .. } => {
            let mut events = Vec::new();
            collect_event_leaves(def.condition(), &mut events);
            if events.is_empty() {
                None
            } else {
                Some(def.condition())
            }
        }
        _ => None,
    }
}

/// Java `compositeSignalPlan`——纯信号复合（AllOf 或顶层 AnyOf，无可达
/// 事件叶且 ≥1 信号叶）。
fn composite_signal_plan(def: &TriggerDefinition) -> Option<&TriggerCondition> {
    match def.condition() {
        TriggerCondition::AllOf { .. } | TriggerCondition::AnyOf { .. } => {
            let mut events = Vec::new();
            collect_event_leaves(def.condition(), &mut events);
            if !events.is_empty() {
                return None;
            }
            let mut signals = Vec::new();
            collect_signal_leaves(def.condition(), &mut signals);
            if signals.is_empty() {
                None
            } else {
                Some(def.condition())
            }
        }
        _ => None,
    }
}

/// Java `compositeMixedSignalPlan`——混合 event+signal 复合（≥1 可达事件
/// 叶 + ≥1 可达信号叶）；事件与信号更新都触发重求值。
fn composite_mixed_signal_plan(def: &TriggerDefinition) -> Option<&TriggerCondition> {
    match def.condition() {
        TriggerCondition::AllOf { .. } | TriggerCondition::AnyOf { .. } => {
            let mut events = Vec::new();
            collect_event_leaves(def.condition(), &mut events);
            if events.is_empty() {
                return None;
            }
            let mut signals = Vec::new();
            collect_signal_leaves(def.condition(), &mut signals);
            if signals.is_empty() {
                None
            } else {
                Some(def.condition())
            }
        }
        _ => None,
    }
}

fn composite_event_runtime_key(def: &TriggerDefinition) -> String {
    format!(
        "{}{OCCURRENCE_SEPARATOR}{}{OCCURRENCE_SEPARATOR}{}",
        def.trigger_id(),
        def.revision(),
        def.device_id()
    )
}

fn composite_eval_key(def: &TriggerDefinition) -> String {
    format!(
        "{}{OCCURRENCE_SEPARATOR}{}",
        def.trigger_id(),
        def.revision()
    )
}

/// Java `clearCompositeEventRuntime`——删除/更新（revision 递增）/禁用时
/// 丢弃运行态并清共享边沿，防陈旧边沿跨条件版本泄漏。
pub(super) fn clear_composite_event_runtime(
    store: &SqliteTriggerStore,
    inner: &mut StoreInner,
    def: &TriggerDefinition,
) {
    let runtime_key = composite_event_runtime_key(def);
    inner.composite_event_runtimes.remove(&runtime_key);
    let eval_key = composite_eval_key(def);
    if let Some(state) = &store.aggregate_edge_state {
        state.clear(&eval_key);
    }
    inner.composite_restart_primed.remove(&eval_key);
}

// ---------- 重启首触发抑制 ----------

fn should_suppress_restart_first_fire(
    inner: &mut StoreInner,
    def: &TriggerDefinition,
    eval_key: &str,
    _truth: Truth,
) -> bool {
    if !inner.definitions_at_startup.contains(def.trigger_id()) {
        return false;
    }
    if inner.composite_restart_primed.contains(eval_key) {
        return false;
    }
    // 重启定义的首次触发：标记 primed，下一次（false→true 后的）触发放行。
    inner.composite_restart_primed.insert(eval_key.to_owned());
    true
}

fn mark_restart_primed_if_applicable(
    inner: &mut StoreInner,
    def: &TriggerDefinition,
    eval_key: &str,
    truth: Truth,
) {
    if !inner.definitions_at_startup.contains(def.trigger_id()) {
        return;
    }
    if truth != Truth::True {
        inner.composite_restart_primed.insert(eval_key.to_owned());
    }
}

// ---------- 能力目录 ----------

/// Java `capabilityOrEmpty`——缓存首次成功读取；失败不缓存（下次重试）。
/// Rust 的 `capabilities()` 签名不可失败（Java 的 catch 是防御宿主
/// RuntimeException），失败缓存分支随之不存在。
fn capability_or_empty(
    store: &SqliteTriggerStore,
    inner: &mut StoreInner,
) -> InformationCapability {
    if let Some(cached) = &inner.cached_capability {
        return cached.clone();
    }
    if let Some(port) = &store.information_center_port {
        let cap = port.capabilities();
        inner.cached_capability = Some(cap.clone());
        return cap;
    }
    InformationCapability::default()
}

// ---------- 条件树遍历与视图 ----------

/// 递归收集可达的 `SignalThresholdCondition` 叶（Java `collectSignalLeaves`）。
fn collect_signal_leaves<'a>(condition: &'a TriggerCondition, out: &mut Vec<&'a TriggerCondition>) {
    match condition {
        TriggerCondition::SignalThreshold { .. } => out.push(condition),
        TriggerCondition::AllOf { conditions, .. } | TriggerCondition::AnyOf { conditions, .. } => {
            for leaf in conditions {
                collect_signal_leaves(leaf, out);
            }
        }
        _ => {}
    }
}

/// 递归收集可达的 `EventCondition` 叶（Java `collectEventLeaves`）。
fn collect_event_leaves<'a>(condition: &'a TriggerCondition, out: &mut Vec<&'a TriggerCondition>) {
    match condition {
        TriggerCondition::Event { .. } => out.push(condition),
        TriggerCondition::AllOf { conditions, .. } | TriggerCondition::AnyOf { conditions, .. } => {
            for leaf in conditions {
                collect_event_leaves(leaf, out);
            }
        }
        _ => {}
    }
}

/// Java `executionPolicyOf`——复合取自身策略，其余 immediate edge。
fn execution_policy_of(condition: &TriggerCondition) -> AggregateExecutionPolicy {
    match condition {
        TriggerCondition::AllOf {
            execution_policy, ..
        }
        | TriggerCondition::AnyOf {
            execution_policy, ..
        } => execution_policy.clone(),
        _ => AggregateExecutionPolicy::immediate_edge(),
    }
}

/// `EventCondition` 变体的借用视图（Java 侧以具体类型直取字段）。
#[derive(Clone, Copy)]
struct EventView<'a> {
    event_type: &'a str,
    subject: Option<&'a str>,
    attributes: &'a HashMap<String, Value>,
    once_per_driving_cycle: bool,
    priority: i32,
}

fn as_event(condition: &TriggerCondition) -> Option<EventView<'_>> {
    if let TriggerCondition::Event {
        event_type,
        subject,
        attributes,
        once_per_driving_cycle,
        priority,
    } = condition
    {
        Some(EventView {
            event_type,
            subject: subject.as_deref(),
            attributes,
            once_per_driving_cycle: *once_per_driving_cycle,
            priority: *priority,
        })
    } else {
        None
    }
}

/// `SignalThresholdCondition` 变体的借用视图。
#[derive(Clone, Copy)]
struct SignalView<'a> {
    signal_uri: &'a str,
}

fn as_signal(condition: &TriggerCondition) -> Option<SignalView<'_>> {
    if let TriggerCondition::SignalThreshold { signal_uri, .. } = condition {
        Some(SignalView { signal_uri })
    } else {
        None
    }
}

/// 提取信号阈值条件的 URI（仅对 `SignalThreshold` 变体调用）。
fn signal_uri_of(condition: &TriggerCondition) -> &str {
    let TriggerCondition::SignalThreshold { signal_uri, .. } = condition else {
        unreachable!("signal_uri_of requires the SignalThreshold variant");
    };
    signal_uri
}

// ---------- 标量工具 ----------

/// Java `toDouble(Object)`——Number 直取、String 解析、其余 None。
fn to_double(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.parse::<f64>().ok(),
        _ => None,
    }
}

/// Java `scalarEquals`——双 Number 走 double 比较，其余 `Value` 相等。
fn scalar_equals(queried: &Value, declared: &Value) -> bool {
    if let (Some(q), Some(d)) = (queried.as_f64(), declared.as_f64()) {
        return q == d;
    }
    queried == declared
}

/// Java `attributesMatch`——required 是 actual 的子集，值按
/// `String.valueOf` 形状比较。
fn attributes_match(required: &HashMap<String, Value>, actual: &HashMap<String, Value>) -> bool {
    for (key, expected) in required {
        let Some(actual_value) = actual.get(key) else {
            return false;
        };
        if value_to_string(actual_value) != value_to_string(expected) {
            return false;
        }
    }
    true
}

/// Java `String.valueOf`（标量）：String 原样、布尔/数字 toString。
fn value_to_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        other => other.to_string(),
    }
}

/// 候选定义的 `createdAt`（持久化列恒非空；空值按 epoch 兜底）。
fn created_at_of(def: &TriggerDefinition) -> DateTime<Utc> {
    def.created_at().copied().unwrap_or(DateTime::UNIX_EPOCH)
}

#[cfg(all(test, feature = "awareness-sqlite"))]
#[path = "materialize_tests.rs"]
mod materialize_tests;
