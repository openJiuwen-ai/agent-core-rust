//! awareness ECA（感知触发）运行时端到端示例——一条命令走完整链路：
//!
//! ```text
//! 定义校验 → SQLite store（schema 自动迁移）→ TriggerRuntime 启动
//!   ├─ 时间源（ScheduledTimeSource）物化 Once 定时触发器
//!   ├─ 事件源（CallbackEventSource）物化 driver.entered 事件触发器
//!   ├─ 信号轮询源（SignalPollingSource，宿主直连）物化温度阈值边沿触发器
//!   └─ TriggerRunWorker claim → dispatch → 打印型 ExecutionGateway 执行
//! 投递流（delivery events）落库回读 → 重开同一个库文件验证定义持久化
//! ```
//!
//! 场景是智能座舱（`car-1`）：
//! - 触发器 A（时间轴）：4 秒后一次性开启空调 → 工具动作；
//! - 触发器 B（事件轴）：驾驶员入座（`driver.entered`）→ Agent 动作；
//! - 触发器 C（信号轴）：车内温度 2 秒后从 25℃ 爬到 35℃，越过 30℃ 阈值
//!   的上升沿（`SignalExecutionStrategy::Edge` + `InMemorySignalEdgeState`）
//!   恰好触发一次 → 工具动作。
//!
//! 无需 LLM、网络与前端；运行（default features 即含 `awareness` 刀）：
//!
//! ```bash
//! cargo run -p openjiuwen-core --example awareness_demo
//! ```

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use chrono_tz::Asia::Shanghai;
use openjiuwen_core::awareness::errors::AwarenessError;
use openjiuwen_core::awareness::information::{
    EventCapability, EventSemanticKind, InformationCapability, InformationCenterPort,
    InformationEvent, QueryRequest, QueryResult, QuerySignalCapability, SubscriptionHandle,
    SubscriptionRequest,
};
use openjiuwen_core::awareness::trigger::cycle::InMemorySignalEdgeState;
use openjiuwen_core::awareness::trigger::execution::{
    ExecutionContext, ExecutionGateway, ExecutionResult,
};
use openjiuwen_core::awareness::trigger::model::{
    AgentAction, SignalExecutionStrategy, SignalOperator, ToolAction, TriggerAction,
    TriggerCondition, TriggerDefinition, TriggerRun, TriggerRunStatus,
};
use openjiuwen_core::awareness::trigger::policy::TriggerObserver;
use openjiuwen_core::awareness::trigger::run::{RetryPolicy, TriggerRunWorker};
use openjiuwen_core::awareness::trigger::source::{
    CallbackEventSource, Clock, EventSource, ScheduledTimeSource, SignalPollingSource,
    StoreBackedEventSourceContext, StoreBackedSignalSourceContext, StoreBackedTimeSourceContext,
    SystemClock,
};
use openjiuwen_core::awareness::trigger::store::sqlite::SqliteTriggerStore;
use openjiuwen_core::awareness::trigger::store::TriggerStore;
use openjiuwen_core::awareness::trigger::validation::TriggerDefinitionValidator;
use openjiuwen_core::awareness::trigger::{AllowAllPermissionPolicy, TriggerRuntime};
use serde_json::json;

const OWNER: &str = "person-1";
const DEVICE: &str = "car-1";
const TEMPERATURE_URI: &str = "car://Vehicle/Cabin/Climate/InteriorTemperature";
const TRIGGER_ONCE: &str = "cabin-once-climate";
const TRIGGER_EVENT: &str = "cabin-driver-greeting";
const TRIGGER_SIGNAL: &str = "cabin-heat-alert";

// ---------------------------------------------------------------------------
// 假件：感知中心 / 打印型执行网关 / 打印型观察者
// ---------------------------------------------------------------------------

/// 模拟座舱感知中心：能力面声明 + 可查询的车内温度信号。
///
/// 温度在 `heat_wave_after` 时刻之前是 25℃，之后跳到 35℃——让信号轴的
/// 上升沿（false → true）在演示过程中真实发生，而不是一开始就满足。
struct CabinCenter {
    heat_wave_after: Instant,
}

impl CabinCenter {
    fn new(heat_wave_after: Instant) -> Self {
        Self { heat_wave_after }
    }
}

impl InformationCenterPort for CabinCenter {
    fn capabilities(&self) -> InformationCapability {
        let entered = EventCapability::new(
            "driver.entered",
            EventSemanticKind::StateTransition,
            Some("cabin.occupancy".to_owned()),
            Some(json!("present")),
            Some("car://Vehicle/Cabin/Seat/DetectStatus/Row1/Pos1".to_owned()),
            Some(json!(true)),
            None,
        )
        .expect("valid capability");
        let mut events = HashMap::new();
        events.insert("driver.entered".to_owned(), entered);
        let mut signals = HashMap::new();
        signals.insert(
            TEMPERATURE_URI.to_owned(),
            QuerySignalCapability::new(TEMPERATURE_URI, 1000, 5000).expect("valid signal"),
        );
        InformationCapability::new(events, signals)
    }

    fn query(&self, request: QueryRequest) -> Result<QueryResult, AwarenessError> {
        let hot = Instant::now() >= self.heat_wave_after;
        let mut values = HashMap::new();
        for uri in request.signal_uris() {
            values.insert(uri.clone(), json!(if hot { 35.0 } else { 25.0 }));
        }
        Ok(QueryResult::new(
            request.request_id().map(str::to_owned),
            values,
            HashMap::new(),
            Utc::now(),
        ))
    }

    fn subscribe(
        &self,
        request: SubscriptionRequest,
    ) -> Result<SubscriptionHandle, AwarenessError> {
        SubscriptionHandle::new(
            "sub-demo-1",
            request.consumer_id(),
            request.event_types().map(str::to_owned).collect(),
            Utc::now(),
        )
    }

    fn unsubscribe(&self, _subscription_id: &str) -> Result<(), AwarenessError> {
        Ok(())
    }
}

/// 打印型执行网关：worker 派发到这里的动作被“执行”（打印）并恒成功。
struct PrintingGateway;

#[async_trait]
impl ExecutionGateway for PrintingGateway {
    async fn execute(
        &self,
        run: &TriggerRun,
        _context: &ExecutionContext,
    ) -> Result<ExecutionResult, AwarenessError> {
        println!(
            "      [gateway] 执行 run {}：trigger={} attempt={} action={}",
            run.run_id(),
            run.trigger_id(),
            run.attempt(),
            describe_action(run.action()),
        );
        Ok(ExecutionResult::succeeded(
            "demo-ok",
            chrono::Duration::zero(),
        ))
    }

    async fn cancel(&self, _run_id: &str) -> Result<(), AwarenessError> {
        Ok(())
    }
}

/// 打印型观察者：实时打印定义创建与 run 的状态迁移（事件在持久化之后发）。
struct PrintingObserver;

impl TriggerObserver for PrintingObserver {
    fn on_definition_created(&self, definition: &TriggerDefinition) {
        println!(
            "    [observer] 定义落库：{}（revision {}）",
            definition.trigger_id(),
            definition.revision()
        );
    }

    fn on_definition_updated(&self, _definition: &TriggerDefinition) {}

    /// MVP 中 run 由 store 直接创建，观察者不可见（钩子预留，Java 同款）。
    fn on_run_created(&self, _run: &TriggerRun) {}

    fn on_run_status_changed(&self, run: &TriggerRun, previous: TriggerRunStatus) {
        println!(
            "    [observer] run {} 状态迁移：{:?} -> {:?}",
            run.run_id(),
            previous,
            run.status()
        );
    }

    fn on_run_finished(&self, run: &TriggerRun) {
        println!(
            "    [observer] run {} 终态 {:?}，output={}",
            run.run_id(),
            run.status(),
            run.output().unwrap_or("<none>"),
        );
    }
}

fn describe_action(action: &TriggerAction) -> String {
    match action {
        TriggerAction::Tool(tool) => format!(
            "tool {}({:?})",
            tool.approved_target().unwrap_or("<resolved-resource>"),
            tool.arguments()
        ),
        TriggerAction::Agent(agent) => {
            format!("agent {}(input={:?})", agent.agent_target(), agent.input())
        }
        other => format!("{other:?}"),
    }
}

fn base_definition(
    trigger_id: &str,
    name: &str,
    condition: TriggerCondition,
    action: TriggerAction,
    next_fire_at: Option<DateTime<Utc>>,
) -> TriggerDefinition {
    let now = Utc::now();
    TriggerDefinition::builder()
        .trigger_id(trigger_id)
        .owner_id(OWNER)
        .device_id(DEVICE)
        .session_id("session-demo")
        .interaction_id("interaction-demo")
        .created_by("user-demo")
        .delivery_key("person-1:car-1")
        .name(name)
        .condition(condition)
        .action(action)
        .next_fire_at(next_fire_at)
        .enabled(true)
        .created_at(Some(now))
        .updated_at(Some(now))
        .build()
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    openjiuwen_core::common::logging::init();
    let start = Instant::now();
    let stamp = || format!("[{:>6}ms]", start.elapsed().as_millis());

    // ── 1. 打开 SQLite store（构造即迁移；临时文件，跑完清理） ───────────
    let db_path = std::env::temp_dir().join(format!(
        "jiuwen-awareness-demo-{}.sqlite",
        uuid::Uuid::new_v4()
    ));
    let connection = rusqlite::Connection::open(&db_path)?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let port = Arc::new(CabinCenter::new(start + Duration::from_secs(2)));
    let store = Arc::new(SqliteTriggerStore::with_information_center_port(
        connection,
        clock.clone(),
        None,                                           // 驾驶周期服务（本示例用不到）
        Some(Arc::new(InMemorySignalEdgeState::new())), // 信号边沿状态：Edge 语义的关键
        Some(port.clone()),                             // 信息中心端口（复合事件能力目录）
    )?);
    let store: Arc<dyn TriggerStore> = store;
    let validator = TriggerDefinitionValidator::new(clock.clone());
    println!(
        "{} [store] 打开 {}（schema v{}）",
        stamp(),
        db_path.display(),
        store_schema_version(&db_path)?
    );

    // ── 2. 注册三条触发器定义（宿主职责：先 validate 再 create） ───────────
    println!(
        "{} [define] 注册三条触发器（时间轴 / 事件轴 / 信号轴）",
        stamp()
    );

    // A：4 秒后一次性开启空调。时间驱动定义必须带 next_fire_at（时间源
    // 只扫描 `enabled=1 AND next_fire_at` 非空的定义）。
    let run_at = Utc::now() + chrono::Duration::seconds(4);
    let once_condition = TriggerCondition::Once {
        run_at,
        timezone: Shanghai,
    };
    let once_definition = base_definition(
        TRIGGER_ONCE,
        "四秒后开启空调",
        once_condition,
        TriggerAction::Tool(ToolAction::approved(
            "cabin.set_climate",
            HashMap::from([("mode".to_owned(), json!("cool"))]),
        )),
        Some(run_at),
    );
    validator.validate(&once_definition)?;
    store.create_definition(&once_definition)?;

    // B：驾驶员入座事件 → Agent 打招呼。事件/信号驱动定义不得带
    // next_fire_at（validator 规则，见 validation 模块）。
    let event_condition =
        TriggerCondition::event("driver.entered", None, HashMap::new(), false, 100)?;
    let event_definition = base_definition(
        TRIGGER_EVENT,
        "入座问候",
        event_condition,
        TriggerAction::Agent(AgentAction::new(
            "cabin-assistant",
            HashMap::from([("greeting".to_owned(), json!("欢迎回来"))]),
        )),
        None,
    );
    validator.validate(&event_definition)?;
    store.create_definition(&event_definition)?;

    // C：温度越过 30℃ 的上升沿恰好触发一次（Edge 策略 + 边沿状态）。
    let signal_condition = TriggerCondition::signal_threshold(
        TEMPERATURE_URI,
        SignalOperator::Gt,
        30.0,
        None,
        SignalExecutionStrategy::Edge,
        None,
    )?;
    let signal_definition = base_definition(
        TRIGGER_SIGNAL,
        "高温告警",
        signal_condition,
        TriggerAction::Tool(ToolAction::approved(
            "cabin.notify",
            HashMap::from([("text".to_owned(), json!("车内温度过高"))]),
        )),
        None,
    );
    validator.validate(&signal_definition)?;
    store.create_definition(&signal_definition)?;

    // ── 3. 信息中心的订阅面（宿主侧订阅事件类型的另一条通路） ─────────────
    let subscription_types: HashSet<String> = ["driver.entered".to_owned()].into();
    let subscription = port.subscribe(SubscriptionRequest::new(
        "demo-consumer",
        subscription_types,
        "http://localhost:8080/callback",
    )?)?;
    println!(
        "{} [center] 订阅事件 driver.entered -> subscription_id={}",
        stamp(),
        subscription.subscription_id()
    );

    // ── 4. 装配 TriggerRuntime（time → event → worker）+ 独立信号源 ───────
    let time_source = Arc::new(ScheduledTimeSource::new(
        Arc::new(StoreBackedTimeSourceContext::new(store.clone())),
        clock.clone(),
        Duration::from_millis(200),
        16,
    )?);
    let event_source = Arc::new(CallbackEventSource::new(Arc::new(
        StoreBackedEventSourceContext::new(store.clone()),
    )));
    // 信号源由宿主直连（TriggerRuntime 不接线信号轴，见 signal 模块文档）。
    let signal_source = SignalPollingSource::new(
        Arc::new(StoreBackedSignalSourceContext::new(store.clone())),
        port.clone(),
        clock.clone(),
        Duration::from_millis(500),
        16,
        DEVICE,
    )?;
    let worker = Arc::new(TriggerRunWorker::new(
        store.clone(),
        Arc::new(PrintingGateway),
        Arc::new(|action: &TriggerAction| match action {
            TriggerAction::Agent(..) => RetryPolicy::agent(
                chrono::Duration::seconds(5),
                2,
                chrono::Duration::milliseconds(100),
            ),
            TriggerAction::Tool(..) => RetryPolicy::idempotent_tool(
                chrono::Duration::seconds(5),
                2,
                chrono::Duration::milliseconds(100),
            ),
            _ => RetryPolicy::non_idempotent_tool(
                chrono::Duration::seconds(5),
                chrono::Duration::milliseconds(100),
            ),
        }),
        Arc::new(AllowAllPermissionPolicy),
        Arc::new(PrintingObserver),
        clock.clone(),
        "demo-worker-1",
        Duration::from_millis(100),
        chrono::Duration::seconds(60),
        4,
    )?);
    let runtime = TriggerRuntime::new(
        store.clone(),
        time_source,
        Some(event_source.clone()),
        worker,
        Arc::new(PrintingGateway),
        Arc::new(AllowAllPermissionPolicy),
        TriggerDefinitionValidator::new(clock.clone()),
    );

    runtime.start()?;
    signal_source.start();
    println!(
        "{} [runtime] 启动完成，health = {:?}",
        stamp(),
        runtime.health().state()
    );

    // ── 5. 事件轴：喂一条驾驶员入座事件（occupancy: false -> true） ────────
    let entered = InformationEvent::new(
        "evt-demo-1",
        "driver.entered",
        DEVICE,
        Some("cabin.occupancy".to_owned()),
        Some(json!(false)),
        Some(json!(true)),
        Utc::now(),
        None,
        HashMap::new(),
    )?;
    println!("{} [event] 喂入 driver.entered 事件", stamp());
    event_source.on_event(&entered);

    // ── 6. 等三条触发器各自跑到终态（时间轴 ~4s / 事件轴即刻 / 信号轴 ~2.5s）─
    let watched = [TRIGGER_ONCE, TRIGGER_EVENT, TRIGGER_SIGNAL];
    let mut finished: HashMap<&str, TriggerRun> = HashMap::new();
    let deadline = start + Duration::from_secs(15);
    while finished.len() < watched.len() && Instant::now() < deadline {
        for trigger_id in watched {
            if finished.contains_key(trigger_id) {
                continue;
            }
            if let Some(run) = store
                .list_runs(trigger_id, 10)?
                .into_iter()
                .find(|run| run.status().is_terminal())
            {
                finished.insert(trigger_id, run);
            }
        }
        if finished.len() < watched.len() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    println!("{} [runs] 全部触发器到达终态：", stamp());
    let mut failures = 0;
    for trigger_id in watched {
        match finished.get(trigger_id) {
            Some(run) => {
                println!(
                    "    {} -> run {}，状态 {:?}（attempt {}，worker {:?}，output {:?}）",
                    trigger_id,
                    run.run_id(),
                    run.status(),
                    run.attempt(),
                    run.worker_id(),
                    run.output(),
                );
                if run.status() != TriggerRunStatus::Succeeded {
                    failures += 1;
                }
            }
            None => {
                failures += 1;
                println!("    {trigger_id} -> 超时未触发");
            }
        }
    }
    if failures > 0 {
        return Err(format!("{failures} 个触发器未成功触发").into());
    }

    // ── 7. 投递流：宿主在 run 终态后追加投递记录，再整体回读 ───────────────
    for trigger_id in watched {
        let run = &finished[trigger_id];
        let payload = json!({"output": run.output().unwrap_or("demo-ok")}).to_string();
        store.append_delivery_event(
            OWNER,
            DEVICE,
            trigger_id,
            run.run_id(),
            "RUN_SUCCEEDED",
            &payload,
            Utc::now(),
        )?;
    }
    let delivered = store.read_delivery_events_after(OWNER, DEVICE, 0, 20)?;
    println!("{} [deliver] 投递流（{} 条）：", stamp(), delivered.len());
    for event in &delivered {
        println!(
            "    #{} {} trigger={} payload={}",
            event.event_id(),
            event.type_(),
            event.trigger_id(),
            event.payload()
        );
    }

    // ── 8. 收尾：停源 → 重开同一个库文件验证持久化 → 清理 ──────────────────
    signal_source.stop();
    runtime.stop();
    println!(
        "{} [runtime] 已停止，health = {:?}",
        stamp(),
        runtime.health().state()
    );

    // 新连接打开同一个文件：schema 版本与三条定义都还在（WAL 支持多连接）。
    let reopened = SqliteTriggerStore::with_clock(rusqlite::Connection::open(&db_path)?, clock)?;
    let survived = reopened.list_definitions(OWNER, DEVICE)?;
    println!(
        "{} [persist] 重开库：schema v{}，定义 {} 条（{:?}）",
        stamp(),
        reopened.schema_version()?,
        survived.len(),
        survived
            .iter()
            .map(|definition| definition.trigger_id())
            .collect::<Vec<_>>()
    );

    drop(reopened);
    // best-effort：主 store 的连接还在 runtime/context 手里，进程退出即释放；
    // 这里能删则删，删不掉也无妨（本来就是临时目录）。
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(db_path.with_extension("sqlite-wal"));
    let _ = std::fs::remove_file(db_path.with_extension("sqlite-shm"));

    println!(
        "{} 端到端链路完成：三轴触发、执行、投递、持久化全部走通。",
        stamp()
    );
    Ok(())
}

/// schema 版本探针：用一条独立连接读 `PRAGMA user_version`（store 的
/// `schema_version()` 是具体类型方法，`Arc<dyn TriggerStore>` 上不可见）。
fn store_schema_version(db_path: &std::path::Path) -> Result<i64, Box<dyn std::error::Error>> {
    let connection = rusqlite::Connection::open(db_path)?;
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    Ok(version)
}
