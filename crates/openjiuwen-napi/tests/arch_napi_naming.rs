//! Architecture gate — openjiuwen-napi 对外命名与「三处契约」同步。
//!
//! 权威口径：《openjiuwen-napi 接口规范》（`~/code/hupii_docs/`）§2（命名铁律）/
//! §3（域前缀白名单）/ §7（错误码两类与号段）/ §9（三处契约同步）/ §10.4（本门禁
//! 断言清单）。本文件是该规范 §10.4 的机器落地。
//!
//! 口径与 openjiuwen-core 的五件门禁同形——**剥注释 + 首个 `#[cfg(test)]` 截断 +
//! 扫描面自检**；粗口径 `grep`（不剥注释、不截断）不参与判定，故文档散文里的旧名
//! 不会误报，而生产代码里的旧名一定会被拦。
//!
//! 断言（spec §10.4）：
//!   1. 每个注册名的域前缀在白名单内（最长匹配 + 词边界），且动词合法；
//!   2. `index.d.ts` 的 `export function` 名集合 == Rust 注册名集合；
//!   3. `sdk/openjiuwen/src/main/ets/Index.ets` 的 re-export 名集合 == 同一集合；
//!   4. 导出总数 == [`EXPECTED_EXPORT_COUNT`]（增删接口须同步改此常量）；
//!   5. B01 前的历史遗留名（37 个）零残留；
//!   6. B 类错误码常量只在单一常量模块（[`B_CLASS_CENTRAL_MODULE`]）定义；
//!   7. 每个注册表排空函数（`fn clear_*`）都被 `napi_cleanup.rs` 调用；
//!   8. `surfaces.toml` 的名集 == Rust 注册名集（**双满射**：漏登记 / 登记陈旧都拦）；
//!   9. `surfaces.toml` 里每个名字的刀 == 它所在文件的刀（[`Manifest::modules`] 对账）；
//!  10. 仓内 `index.d.ts` / `Index.ets` == `full` 档的生成物（跑生成脚本 `--check`）；
//!  11. 底座文件（8 个）恒在：(a) 文件体内零 `#[cfg(feature …)]`、(b) 不引用任何刀
//!      模块、(c) `lib.rs` 里其 `mod` 声明与注册点都不挂 cfg；
//!  12. 随刀出图的模块**三处都挂该刀的 cfg**（§15.1–15.3；配 [`PENDING_KNIVES`] 双向判）；
//!  13. 刀 → 刀的引用必须落在**引用方的 feature 闭包**内（否则窄档编不过）。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// `full` 档的接口总数（spec §9：三处契约同数）。**增删接口必须改这里**——这正是本
/// 断言的意义：接口面变动不可能悄悄溜过评审。
///
/// 沿革：B01 重写批落地后 86；**B02（a2a server 面）新增 15 ⇒ 101**；
/// **B03（duplexagent 基座）新增 14 ⇒ 115**；
/// **B04（duplexagent 交互面）新增 25 ⇒ 140**；
/// **B05（workflow 面）新增 14 ⇒ 154**；
/// **B06（store 面）新增 20 ⇒ 174**；
/// **B07（multi_agent 面）新增 20 ⇒ 194**；
/// **B08（memory 面）新增 14 ⇒ 208**；
/// **B09（session + controller + runner + tools）新增 13 ⇒ 221**；
/// **B10（agents 补面 + context + common）新增 7 ⇒ 228**；
/// **B11（plugin + remoteAgentAccess）新增 17 ⇒ 245**。
///
/// NB2（2026-10-14）起本常量只钉 **`full` 档**这一条回归线（防切刀顺手删面）；
/// 其余档位的期望集由 [`expected_names`] 从 `surfaces.toml` 算，不再硬编码。
const EXPECTED_EXPORT_COUNT: usize = 245;

/// 源真值文件（§16.2 方案 A）：surface 名 → 所属刀 + 模块 → 刀。
const MANIFEST_FILE: &str = "surfaces.toml";
/// 档位定义所在（§13.2）：`[features]` 里 `l0`/`l1`/`l2`/`full` 的成员。
const CARGO_MANIFEST: &str = "Cargo.toml";
/// 底座刀名：8 个底座文件恒在、无 cfg，故任何档位都启用它（§16.2 / §14.2）。
const BASE_KNIFE: &str = "base";
/// 四档（§13.2，与 core 同名同序）。
const TIERS: &[&str] = &["l0", "l1", "l2", "full"];
/// 生成脚本（d.ts / ets 的按档产物）——断言 10 复跑它。
const GEN_SCRIPT: &str = "scripts/gen_napi_surfaces.py";

/// B 类错误码常量的**唯一**定义处（spec §7.4 集中化）。
const B_CLASS_CENTRAL_MODULE: &str = "napi_error_codes.rs";

/// 域前缀白名单（spec §3）。**最长匹配优先**，故 `contextEngine` 胜过 `context`、
/// `a2aServer` 胜过 `a2a`。不在表内的前缀即违例——新增模块须先补 §3（§10.5）。
///
/// 这条断言同时替 §3「反例对照」表兜底：`sess*` / `wf*` / `wkf*` / `mem*` / `ce*` /
/// `sys*` / `team*` / `duplex*` / `ctx*` 没有一个能匹配上表内前缀，故一律拦下；
/// 而 `sysOperation*` 因「前缀 + 大写词边界」的要求，不会被误判成 `sys*`。
const DOMAIN_PREFIXES: &[&str] = &[
    "a2aServer",
    "a2a",
    "duplexAgent",
    "multiAgent",
    "agent",
    "workflow",
    "controller",
    "session",
    "contextEngine",
    "context",
    "memory",
    "checkpoint",
    "kv",
    "tool",
    "mcp",
    "model",
    "sysOperation",
    "plugin",
    "runner",
    "remoteAgentAccess",
    "common",
];

/// 动词词表（spec §2-4，全小写；§2-4 明言「可扩充」）。取名字里**首个驼峰词**
/// 小写后比对。含 §2-5 的布尔谓词 `is`/`has`/`can`（`runnerIsStarted`）。
const VERBS: &[&str] = &[
    // spec §2-4 原始词表
    "get", "set", "create", "destroy", "dispose", "list", "add", "remove", "invoke", "stream",
    "register", "unregister", "emit", "start", "stop", "load", "connect", "disconnect", "run",
    "match", "send", "poll",
    // §2-5 布尔谓词
    "is", "has", "can",
    // 本批实际用到、按 §2-4「可扩充」补入的完整动词
    "configure", "generate", "release", "call", "attach", "read", "write", "execute", "search",
    "save", "compress", "pop", "clear", "cancel", "fetch", "merge", "from", "resolve",
    "normalize", "build", "extract", "append", "convert", "handle",
    // B03（duplexagent 基座）补入的完整动词——流桥的两张推送面
    "forward", "flush",
    // B04（duplexagent 交互面）补入的完整动词——门控工具登记表的生命周期
    "park", "approve", "mark", "complete",
    // B05（workflow 面）补入的完整动词——`workflowDraw` 的 Mermaid 渲染
    "draw",
    // B06（store 面）补入的完整动词——KV 面的三个存储动词
    // `put`（`kvPut`：写一个键；HTTP/Redis 一致的领域词，`set` 在 KV 面已用于
    // `kvSetExclusive` 的限定词位置）、`delete`（`kvDelete` / `kvDeleteByPrefix` /
    // `kvDeleteBatch` / `checkpointDelete`；core 与 jni 两端都叫 `delete`）、
    // `exists`（`kvExists` / `checkpointExists`；沿 core `is_exists` 与 redis
    // `EXISTS` 的领域词，取代 `is`/`has` 以免与 §2-5 的布尔谓词位混淆）。
    "put", "delete", "exists",
    // B07（multi_agent 面）补入的三个完整动词——队内通信与订阅面。
    // `publish`（`multiAgentPublish`：总线主题发布；core `TeamRuntime::publish`、
    // Python 同名）、`subscribe` / `unsubscribe`（`multiAgentSubscribe` /
    // `multiAgentUnsubscribe`：订阅表增删；core `TeamRuntime::subscribe/
    // unsubscribe`、Python 同名）。三者都是消息中间件的领域词，`set`/`add` 都不是
    // 它们的同义词（订阅是「按主题登记」，不是「给对象加成员」）。
    "publish", "subscribe", "unsubscribe",
    // B08（memory 面）补入的六个完整动词——mem0 provider 的方法名逐一沿 core
    // `MemoryProvider` 的同名方法，不另造字面量：
    // `initialize`（`memoryInitializeMem0Provider`：core `initialize`，建连接 /
    // 置 `is_initialized`）、`prefetch`（`memoryPrefetchMem0Provider`：core
    // `prefetch`，取一段预热文本）、`sync`（`memorySyncMem0ProviderTurn`：core
    // `sync_turn`，把一轮问答写回）、`notify`（`memoryNotifyMem0ProviderSessionEnd`：
    // core `on_session_end`，会话收尾通知）、`shutdown`
    // （`memoryShutdownMem0Provider`：core `shutdown`，取消 warm-up / 丢客户端）、
    // `queue`（`memoryQueueMem0ProviderPrefetch`：core `queue_prefetch`，火忘预热）。
    // 六个都是**完整动词**，`set` / `call` / `start` / `stop` / `send` 都不是它们的
    // 同义词（`initialize` ≠ `start`：它建连接并置初始化位，core 里是独立方法名）。
    "initialize", "prefetch", "sync", "notify", "shutdown", "queue",
    // B09（session + controller + runner + tools 面）补入的两个完整动词：
    // `update`（`sessionUpdateState`：把一段 JSON 合并进会话的全局状态；jni
    // `nativeUpdateStateBySessionId`、core `AgentSessionApi::update_state` 同名，
    // `set` 不是它的同义词——它 merge 而不 replace）、
    // `parse`（`toolParseCard`：把一份 `cardJson` 解析成规范化后的 ToolCard 字段
    // 面；`get` / `read` 都不是这个 JSON→struct 动作的词）。
    "update", "parse",
    // B11（plugin 面）补入的两个完整动词——上下文插件的两个 ABI 调用，沿 core
    // `ContextEngineRef::compact` / `assemble` 的同名方法（`plugin_sdk` 的
    // `ContextEngineVTable` 也如此命名）。`compress`
    // （`contextCompress` 在用）不是它们的同义词——那是会话上下文的压缩，
    // 这里是插件 ABI 的「压紧稳定前缀 / 组装可变段」两步。
    "compact", "assemble",
];

/// **名词打头**的豁免名单——`context*` 四个取值器（`Size`/`Id`/`Statistic`/
/// `SessionId` 是名词不是动词）。它们是 Q13 拍板保留的 getter 简写（对照
/// `ceContextContextId` → `contextId`「去冗余」），故不按 `<动词><名词>` 判。
///
/// 注意 `modelCallId{Set,Get,Clear}` **不在此列**：其首词提取落在 `Call`，按
/// `<域>CallId<动词>` 读即合规，门禁自然放行。
const NOUN_FIRST_ALLOWED: &[&str] = &["contextSize", "contextId", "contextStatistic", "contextSessionId"];

/// B01 前的历史遗留名（`git show HEAD:crates/openjiuwen-napi/index.d.ts` 与当前
/// 集合之差）。命名规范化后**一个都不许回来**——这是本门禁对「重构即规范化」
/// 这条用户指令的机器保证。
const FORBIDDEN_LEGACY_NAMES: &[&str] = &[
    "add",
    "addCallbackTool",
    "addTool",
    "ceAddMessages",
    "ceClearMessages",
    "ceContextCompress",
    "ceContextContextId",
    "ceContextPopMessages",
    "ceContextSessionId",
    "ceContextSize",
    "ceContextStatistic",
    "ceCreate",
    "ceCreateContext",
    "ceDispose",
    "ceGetContext",
    "ceGetContextWindow",
    "ceGetMessages",
    "ceSaveContexts",
    "ceSetMessages",
    "configure",
    "createControllerAgent",
    "createReActAgent",
    "destroy",
    "emitCustomModelEvent",
    "getCard",
    "invoke",
    "registerCustomModel",
    "stream",
    "sysCreate",
    "sysDestroy",
    "sysExecuteCmd",
    "sysExecuteCode",
    "sysListFiles",
    "sysReadFile",
    "sysSearchFiles",
    "sysWriteFile",
    "unregisterCustomModel",
];

// ---------------------------------------------------------------
// 扫描基建（与 core 五件门禁同形）
// ---------------------------------------------------------------

fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// 生成脚本的解释器：优先找能 `import tomllib`（Python 3.11+）的候选；
/// 找不到时接受带 `tomli` backport 的 Python 3.10。版本化候选（`python3.11` 等）
/// 排在无版本候选之后——无版本名在 PATH 里通常已指向用户默认解释器，只有它太旧
/// 时才回落到明确的版本名。
fn python_with_module(module: &str) -> Option<std::process::Command> {
    for candidate in [
        "python3",
        "python",
        "py",
        "python3.13",
        "python3.12",
        "python3.11",
        "python3.10",
    ] {
        if let Ok(out) = std::process::Command::new(candidate)
            .args(["-c", &format!("import {module}")])
            .output()
        {
            if out.status.success() {
                return Some(std::process::Command::new(candidate));
            }
        }
    }
    None
}

fn python_command() -> std::process::Command {
    python_with_module("tomllib")
        .or_else(|| python_with_module("tomli"))
        .unwrap_or_else(|| std::process::Command::new("python3"))
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display())) {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rs_files(&path, out);
        } else if path.extension().map(|e| e == "rs").unwrap_or(false) {
            out.push(path);
        }
    }
}

/// 剥掉 `//` 行注释与 `/* */` 块注释，**保留字符串字面量**（故 `b"agentStream\0"`
/// 原样存活，而字面量里的 `//` 不会误截断）。这是 core 门禁「剥注释」口径的等价物，
/// 目的是让 doc 散文里的名字不参与判定。
fn strip_comments(src: &str) -> String {
    #[derive(PartialEq)]
    enum St {
        Normal,
        Line,
        Block,
        Str,
    }
    let b = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut st = St::Normal;
    let mut i = 0usize;
    while i < b.len() {
        let c = b[i];
        match st {
            St::Normal => {
                if c == b'/' && i + 1 < b.len() && b[i + 1] == b'/' {
                    st = St::Line;
                    i += 2;
                } else if c == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
                    st = St::Block;
                    i += 2;
                } else if c == b'"' {
                    out.push('"');
                    st = St::Str;
                    i += 1;
                } else {
                    out.push(c as char);
                    i += 1;
                }
            }
            St::Line => {
                if c == b'\n' {
                    out.push('\n');
                    st = St::Normal;
                }
                i += 1;
            }
            St::Block => {
                if c == b'*' && i + 1 < b.len() && b[i + 1] == b'/' {
                    st = St::Normal;
                    i += 2;
                } else {
                    if c == b'\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
            }
            St::Str => {
                out.push(c as char);
                if c == b'\\' && i + 1 < b.len() {
                    out.push(b[i + 1] as char);
                    i += 2;
                    continue;
                }
                if c == b'"' {
                    st = St::Normal;
                }
                i += 1;
            }
        }
    }
    out
}

/// 剔除 `#[cfg(test)]` 项：测试代码不属于对外接口面。
///
/// **与 core 五件门禁的「首个 `#[cfg(test)]` 截断」不同**——那里测试段落在文件尾部，
/// 截断即可；本 crate 的 `#[cfg(test)] mod tests` 大多排在**注册表函数之前**
/// （如 `napi_mcp.rs`：tests 在 112 行、ohos 注册面在 152 行），截断会把整张
/// 注册表一起切掉。故此处按**项**剔除：逐行跟踪大括号深度，跳过该测试项的整块。
/// 跳块时跳过字符串字面量，故 `r#"{"id":"sys1"}"#` 里的花括号不影响配平。
fn production_part(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut skipping = false; // 正在跳过某个 #[cfg(test)] 项
    let mut started = false; // 该项已见到开括号
    let mut depth: i32 = 0;
    for line in src.split_inclusive('\n') {
        if !skipping {
            if line.trim_start().starts_with("#[cfg(test)]") {
                // 单行项（`#[cfg(test)] use …;`）直接丢这一行即可。
                if line.contains(';') {
                    continue;
                }
                skipping = true;
                started = false;
                depth = 0;
                // 落到下面同一行继续数括号（属性行通常不含花括号）。
            } else {
                out.push_str(line);
                continue;
            }
        }
        let mut in_str = false;
        let mut escaped = false;
        for c in line.chars() {
            if in_str {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == '"' {
                    in_str = false;
                }
                continue;
            }
            match c {
                '"' => in_str = true,
                '{' => {
                    depth += 1;
                    started = true;
                }
                '}' => depth -= 1,
                _ => {}
            }
        }
        if started && depth <= 0 {
            skipping = false;
            out.push('\n'); // 占位换行，保持行号大致对应
        }
    }
    out
}

/// 从 `from` 起读下一个 `"…"` 字面量内容（NAPI 名字不含 `\`，无需处理转义）。
fn read_string_literal(hay: &str, from: usize) -> Option<String> {
    let b = hay.as_bytes();
    let mut i = from;
    while i < b.len() && b[i] != b'"' {
        i += 1;
    }
    if i >= b.len() {
        return None;
    }
    let start = i + 1;
    let mut j = start;
    while j < b.len() && b[j] != b'"' {
        j += 1;
    }
    if j >= b.len() {
        return None;
    }
    Some(hay[start..j].to_string())
}

/// 收集 `needle` 之后紧跟的字符串字面量。
fn literals_after(hay: &str, needle: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = hay[from..].find(needle) {
        let start = from + rel + needle.len();
        if let Some(lit) = read_string_literal(hay, start) {
            out.push(lit);
        }
        from = start;
    }
    out
}

/// Rust 侧**实际注册**的对外名字（`method!("name", …)` + 显式
/// `utf8name: b"name\0"` 两种形态）。
/// 注册名 → 它被注册在哪个源文件（文件名词干，如 `napi_react_agent`）。
/// 名字与文件的对应关系是断言 9 的对账依据（名字的刀必须等于其文件的刀）。
fn rust_registrations() -> BTreeMap<String, String> {
    let src_dir = crate_root().join("src");
    let mut files = Vec::new();
    rs_files(&src_dir, &mut files);
    assert!(
        files.len() >= 15,
        "扫描面自检失败：src/ 下只找到 {} 个 .rs，远少于预期（路径错了？）",
        files.len()
    );

    let mut names = BTreeMap::new();
    for f in &files {
        let stem = f
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        let raw = fs::read_to_string(f).unwrap_or_else(|e| panic!("读 {}: {e}", f.display()));
        let code = production_part(&strip_comments(&raw));
        let mut found: Vec<String> = Vec::new();
        // `method!(` 出现在调用点；宏定义体是 `macro_rules! method {`，不含 `method!(`。
        found.extend(literals_after(&code, "method!("));
        // 显式描述符：`utf8name: b"agentStream\0"`（`concat!` 形态不含 `utf8name: b`）。
        // 剥掉 C 串尾的 NUL —— 源码里写的是两个字符 `\` `0`。
        found.extend(
            literals_after(&code, "utf8name: b")
                .iter()
                .map(|n| n.trim_end_matches("\\0").trim_end_matches('\0').to_string()),
        );
        for n in found {
            let prev = names.insert(n.clone(), stem.clone());
            assert!(
                prev.is_none(),
                "注册名 `{n}` 在 {} 与 {stem} 里各注册了一次（一个名字只能有一个家）",
                prev.unwrap_or_default()
            );
        }
    }
    assert!(
        names.len() >= 80,
        "扫描面自检失败：只解析出 {} 个注册名，远少于预期（注册形态变了？）",
        names.len()
    );
    names
}

/// 全部注册名。
fn rust_registered_names() -> BTreeSet<String> {
    rust_registrations().into_keys().collect()
}

// ---------------------------------------------------------------
// surfaces.toml（源真值）+ Cargo.toml `[features]`（档位定义）的手写解析
// —— 本文件不引第三方依赖（与 core 五件门禁同口径：只看文本、只用手写扫描）。
// 两张表都是本项目自产自用的极窄格式，解析器只认「`key = "value"` / `key = [...]`」
// 与 `#` 行注释；格式一改，解析器的 panic 会直接指出来。
// ---------------------------------------------------------------

/// `surfaces.toml` 的两张表。
struct Manifest {
    /// 模块（文件名词干）→ 刀。跨两刀者写作 `A+B`（当前只有 `napi_registry`：它
    /// 自身不注册面，故 `[surfaces]` 里不出现该形态）。
    modules: BTreeMap<String, String>,
    /// surface 名 → 刀。
    surfaces: BTreeMap<String, String>,
}

fn read_manifest() -> Manifest {
    let path = crate_root().join(MANIFEST_FILE);
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("读 {}: {e}", path.display()));
    let mut modules = BTreeMap::new();
    let mut surfaces = BTreeMap::new();
    let mut section = String::new();
    for (no, line) in src.lines().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if let Some(rest) = t.strip_prefix('[') {
            section = rest
                .strip_suffix(']')
                .unwrap_or_else(|| panic!("{}:{} 段落头未闭合: {t}", path.display(), no + 1))
                .trim()
                .to_string();
            assert!(
                section == "modules" || section == "surfaces",
                "{}:{} 未知段落 `[{section}]`",
                path.display(),
                no + 1
            );
            continue;
        }
        let (k, v) = t.split_once('=').unwrap_or_else(|| {
            panic!("{}:{} 不是 `key = \"value\"`: {t}", path.display(), no + 1)
        });
        let key = k.trim().to_string();
        let val = v.trim().trim_matches('"').to_string();
        let table = match section.as_str() {
            "modules" => &mut modules,
            "surfaces" => &mut surfaces,
            other => panic!("{}:{} 在 `[{other}]` 之前就有键值行", path.display(), no + 1),
        };
        assert!(
            table.insert(key.clone(), val).is_none(),
            "{}:{} `{key}` 在 `[{section}]` 里重复出现",
            path.display(),
            no + 1
        );
    }
    assert!(
        modules.len() >= 20 && surfaces.len() >= 200,
        "{} 扫描面自检失败：模块 {} 项 / 面 {} 项（远少于预期）",
        path.display(),
        modules.len(),
        surfaces.len()
    );
    Manifest { modules, surfaces }
}

/// `Cargo.toml` 的 `[features]` 段。
fn read_features() -> BTreeMap<String, Vec<String>> {
    let path = crate_root().join(CARGO_MANIFEST);
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("读 {}: {e}", path.display()));
    let body_start = src
        .find("\n[features]")
        .unwrap_or_else(|| panic!("{} 里找不到 `[features]` 段", path.display()))
        + "\n[features]".len();
    let rest = &src[body_start..];
    let body_end = rest.find("\n[").unwrap_or(rest.len());
    let body = &rest[..body_end];

    /// 从 `s` 的 `i` 处读一个 `"..."` 字面量，返回（内容, 之后的偏移）。
    fn lit(s: &str, mut i: usize) -> (String, usize) {
        while !s[i..].starts_with('"') {
            i += 1;
        }
        let mut out = String::new();
        let mut it = s[i + 1..].chars();
        while let Some(c) = it.next() {
            if c == '"' {
                break;
            }
            out.push(c);
            i += 1;
        }
        (out, i + 2)
    }

    let mut out = BTreeMap::new();
    let mut i = 0;
    let bytes = body.as_bytes();
    while i < body.len() {
        // 跳过空白与注释行
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        if bytes[i] == b'#' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // 读 key
        let key_start = i;
        while i < bytes.len() && bytes[i] != b'=' {
            i += 1;
        }
        let key = body[key_start..i].trim().to_string();
        i += 1; // 跳过 '='
        while i < bytes.len() && (bytes[i] as char).is_whitespace() {
            i += 1;
        }
        assert!(
            i < bytes.len() && bytes[i] == b'[',
            "{} 的 `{key}` 不是数组形态（本解析器只认 `key = [..]`）",
            path.display()
        );
        i += 1;
        let mut items = Vec::new();
        loop {
            while i < bytes.len() && (bytes[i] as char).is_whitespace() {
                i += 1;
            }
            if bytes[i] == b']' {
                i += 1;
                break;
            }
            if bytes[i] == b',' {
                i += 1;
                continue;
            }
            let (v, next) = lit(body, i);
            items.push(v);
            i = next;
        }
        assert!(
            out.insert(key.clone(), items).is_none(),
            "{} 里 `{key}` 定义了两次",
            path.display()
        );
    }
    assert!(
        out.contains_key("full"),
        "{} 的 `[features]` 里找不到 `full` 档（§13.2）",
        path.display()
    );
    out
}

/// 档位 → 启用的刀名集（本 crate 的 feature 传递闭包；`openjiuwen-core/F` 这类
/// 外部引用不参与展开）。底座刀 [`BASE_KNIFE`] 恒在其中。
fn enabled_knives(features: &BTreeMap<String, Vec<String>>, profile: &str) -> BTreeSet<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut stack = vec![profile.to_string()];
    while let Some(f) = stack.pop() {
        if !seen.insert(f.clone()) {
            continue;
        }
        let items = features.get(&f).unwrap_or_else(|| {
            panic!(
                "档位/刀 `{f}` 不在 {} 的 `[features]` 里——先声明它",
                CARGO_MANIFEST
            )
        });
        for it in items {
            // `openjiuwen-core/xxx` 是 core 侧的 feature，不在本 crate 展开。
            if !it.contains('/') && !it.contains(':') {
                stack.push(it.clone());
            }
        }
    }
    seen.insert(BASE_KNIFE.to_string());
    seen
}

/// 某档的**期望注册名集**（§16.3）：清单里"所属刀已启用"的那些名字。
fn expected_names(m: &Manifest, features: &BTreeMap<String, Vec<String>>, profile: &str) -> BTreeSet<String> {
    let on = enabled_knives(features, profile);
    m.surfaces
        .iter()
        .filter(|(_, knife)| on.contains(*knife))
        .map(|(name, _)| name.clone())
        .collect()
}

/// `index.d.ts` 的 `export function` 名（跳过 `export type`）。
fn dts_names() -> BTreeSet<String> {
    let path = crate_root().join("index.d.ts");
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("读 {}: {e}", path.display()));
    src.lines()
        .filter_map(|l| l.strip_prefix("export function "))
        .filter_map(|rest| rest.split('(').next())
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect()
}

/// HAR 门面 `Index.ets` 的 re-export 名（`export {a,b,c} from 'libjiuwenrust_napi.so'`）。
fn ets_reexport_names() -> BTreeSet<String> {
    let path = crate_root().join("sdk/openjiuwen/src/main/ets/Index.ets");
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("读 {}: {e}", path.display()));
    let open = src
        .find("export {")
        .unwrap_or_else(|| panic!("{} 里找不到 `export {{` 行", path.display()));
    let close = src[open..]
        .find("} from")
        .map(|i| open + i)
        .unwrap_or_else(|| panic!("{} 里找不到 `}} from`", path.display()));
    src[open + "export {".len()..close]
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// 最长匹配取域前缀；要求前缀之后紧跟**大写**（词边界），否则不算命中。
fn split_domain_prefix(name: &str) -> Option<(&'static str, &str)> {
    let mut best: Option<&'static str> = None;
    for p in DOMAIN_PREFIXES {
        let Some(rest) = name.strip_prefix(p) else { continue };
        let boundary = rest.chars().next().map(|c| c.is_ascii_uppercase()).unwrap_or(false);
        if !boundary {
            continue;
        }
        if best.map(|b| p.len() > b.len()).unwrap_or(true) {
            best = Some(p);
        }
    }
    best.map(|p| (p, &name[p.len()..]))
}

/// 取驼峰首词（`GetMessages` → `Get`；`IsStarted` → `Is`；`FromA2aResponse` → `From`）。
fn leading_camel_word(rest: &str) -> String {
    let mut end = rest.len();
    let mut prev = ' ';
    for (i, c) in rest.char_indices() {
        if i == 0 {
            if !c.is_ascii_uppercase() {
                return rest.to_string();
            }
            prev = c;
            continue;
        }
        if c.is_ascii_uppercase() && prev.is_ascii_lowercase() {
            end = i;
            break;
        }
        prev = c;
    }
    rest[..end].to_string()
}

/// 词表比对用的小写键。
fn verb_key(rest: &str) -> String {
    leading_camel_word(rest).to_ascii_lowercase()
}

/// 收集 `fn clear_*` 的声明名（注册表排空函数，spec §8.3）。
fn clear_fn_names() -> BTreeSet<String> {
    let src_dir = crate_root().join("src");
    let mut files = Vec::new();
    rs_files(&src_dir, &mut files);
    let mut out = BTreeSet::new();
    for f in &files {
        let raw = fs::read_to_string(f).unwrap_or_else(|e| panic!("读 {}: {e}", f.display()));
        let code = production_part(&strip_comments(&raw));
        let mut from = 0usize;
        while let Some(rel) = code[from..].find("fn clear_") {
            let start = from + rel + "fn ".len();
            let rest = &code[start..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if let Some(paren) = rest[name.len()..].chars().next() {
                if paren == '(' {
                    out.insert(name);
                }
            }
            from = start + 1;
        }
    }
    out
}

// ---------------------------------------------------------------
// 断言 1：命名铁律（spec §2 / §3）
// ---------------------------------------------------------------

#[test]
fn names_follow_domain_prefix_and_verb_rule() {
    let mut violations = Vec::new();
    for name in rust_registered_names() {
        if name.is_empty() {
            continue;
        }
        let Some((prefix, rest)) = split_domain_prefix(&name) else {
            violations.push(format!("`{name}`：域前缀不在 §3 白名单内（或前缀后无大写词边界）"));
            continue;
        };
        if NOUN_FIRST_ALLOWED.contains(&name.as_str()) {
            continue;
        }
        let verb = verb_key(rest);
        if !VERBS.contains(&verb.as_str()) {
            violations.push(format!(
                "`{name}`：前缀 `{prefix}` 合法，但首词 `{}` 不在动词词表（§2-4）里",
                leading_camel_word(rest)
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "命名违例 {} 处（spec §2/§3）:\n  {}",
        violations.len(),
        violations.join("\n  ")
    );
}

// ---------------------------------------------------------------
// 断言 5：历史遗留名零残留
// ---------------------------------------------------------------

#[test]
fn legacy_names_never_return() {
    let mut hits = Vec::new();
    let rust = rust_registered_names();
    for legacy in FORBIDDEN_LEGACY_NAMES {
        if rust.contains(*legacy) {
            hits.push(format!("Rust 注册名 `{legacy}`"));
        }
        if dts_names().contains(*legacy) {
            hits.push(format!("index.d.ts `{legacy}`"));
        }
        if ets_reexport_names().contains(*legacy) {
            hits.push(format!("Index.ets `{legacy}`"));
        }
    }
    assert!(
        hits.is_empty(),
        "B01 前的遗留名回归 {} 处：\n  {}",
        hits.len(),
        hits.join("\n  ")
    );
}

// ---------------------------------------------------------------
// 断言 2 / 3 / 4：三处契约同步
// ---------------------------------------------------------------

#[test]
fn rust_and_typescript_declaration_agree() {
    let rust = rust_registered_names();
    let dts = dts_names();
    let missing_in_dts: Vec<_> = rust.difference(&dts).cloned().collect();
    let extra_in_dts: Vec<_> = dts.difference(&rust).cloned().collect();
    assert!(
        missing_in_dts.is_empty() && extra_in_dts.is_empty(),
        "三处契约不同步（spec §9）：\n  只在 Rust 注册、.d.ts 缺: {missing_in_dts:?}\n  只在 .d.ts、Rust 缺: {extra_in_dts:?}"
    );
}

#[test]
fn har_reexport_agrees_with_rust() {
    let rust = rust_registered_names();
    let ets = ets_reexport_names();
    // 按名 re-export 的代价：漏一个名，应用层拿到的是 `undefined`（不是编译错）。
    let missing: Vec<_> = rust.difference(&ets).cloned().collect();
    let extra: Vec<_> = ets.difference(&rust).cloned().collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "HAR 门面 Index.ets 与 Rust 注册面不同步：\n  漏 export: {missing:?}\n  多 export: {extra:?}"
    );
}

#[test]
fn export_count_is_expected() {
    let rust = rust_registered_names();
    assert_eq!(
        rust.len(),
        EXPECTED_EXPORT_COUNT,
        "接口总数变了（{EXPECTED_EXPORT_COUNT} → {}）。增删接口属对外面变更，须同步改 EXPECTED_EXPORT_COUNT 并复核 .d.ts / Index.ets / 规范 §9",
        rust.len()
    );
}

// ---------------------------------------------------------------
// 断言 4（NB2 起按档）：`full` 档回归线 + 各档期望集
// ---------------------------------------------------------------

/// `full` 档仍注册全部 245 面——切刀不许顺手删面（§16.3 的回归线）。
#[test]
fn full_tier_still_names_every_surface() {
    let m = read_manifest();
    let f = read_features();
    let expected = expected_names(&m, &f, "full");
    assert_eq!(
        expected.len(),
        EXPECTED_EXPORT_COUNT,
        "`full` 档的期望面数 {} != {EXPECTED_EXPORT_COUNT}——要么清单漏了名字，要么 Cargo.toml 的 \
         `full` 少列了一刀",
        expected.len()
    );
    assert_eq!(
        expected,
        m.surfaces.keys().cloned().collect::<BTreeSet<_>>(),
        "`full` 档没能覆盖清单里的全部面（`full` 应含 13 刀 ⇒ 恒等式）"
    );
}

/// 各档期望集：非空、逐级包含（`l0 ⊆ l1 ⊆ l2 ⊆ full`）、且 `l0` 恰为底座面。
///
/// `l0` 这一条的判据是**集合相等**而非计数：底座刀恒启用，故 `l0` 档的面集就是
/// 「刀 == base」的那 29 个（§16.2）。等号两侧都从文件推出来，没有魔法数。
#[test]
fn tiers_are_monotone_and_l0_is_the_base_surface_set() {
    let m = read_manifest();
    let f = read_features();

    let mut prev: BTreeSet<String> = BTreeSet::new();
    for tier in TIERS {
        let cur = expected_names(&m, &f, tier);
        assert!(!cur.is_empty(), "`{tier}` 档的期望面集是空的（档位定义漏了成员？）");
        let lost: Vec<_> = prev.difference(&cur).cloned().collect();
        assert!(
            lost.is_empty(),
            "档位不再逐级包含：`{tier}` 比上一档少了 {} 个面 {lost:?}（§13.2 的档位应层层加码）",
            lost.len()
        );
        prev = cur;
    }

    let l0 = expected_names(&m, &f, "l0");
    let base: BTreeSet<String> = m
        .surfaces
        .iter()
        .filter(|(_, k)| k.as_str() == BASE_KNIFE)
        .map(|(n, _)| n.clone())
        .collect();
    assert_eq!(
        l0, base,
        "`l0` 档的期望面集应恰为底座面集（底座刀恒启用、`l0 = []` 不加任何面刀）"
    );
}

// ---------------------------------------------------------------
// 断言 8 / 9：`surfaces.toml` 与 Rust 注册面互满射、且刀与文件对账
// ---------------------------------------------------------------

/// 清单 ↔ Rust 注册面**双满射**：新面漏登记、或旧面已删而清单未清，都会红。
#[test]
fn manifest_matches_registered_surfaces() {
    let m = read_manifest();
    let rust = rust_registered_names();
    let listed: BTreeSet<String> = m.surfaces.keys().cloned().collect();
    let missing_in_manifest: Vec<_> = rust.difference(&listed).cloned().collect();
    let stale_in_manifest: Vec<_> = listed.difference(&rust).cloned().collect();
    assert!(
        missing_in_manifest.is_empty() && stale_in_manifest.is_empty(),
        "`{MANIFEST_FILE}` 与 Rust 注册面不同步（§16.2 方案 A 的源真值必须完整）：\n  \
         注册了但清单没登记: {missing_in_manifest:?}\n  清单有但 Rust 已无: {stale_in_manifest:?}"
    );
}

/// 每个名字的刀 == 它所在文件的刀——防手工把名字归错刀（切刀时按文件 cfg，
/// 名字归错刀 = 生成的 d.ts 与实际注册面不符）。
#[test]
fn manifest_knives_match_their_module_file() {
    let m = read_manifest();
    let reg = rust_registrations();
    let mut bad = Vec::new();
    for (name, knife) in &m.surfaces {
        let file = reg
            .get(name)
            .unwrap_or_else(|| panic!("`{name}` 不在 Rust 注册面里（断言 8 会先报）"));
        let file_knife = m
            .modules
            .get(file)
            .unwrap_or_else(|| panic!("`{file}.rs` 不在 `[modules]` 表里"));
        // 跨两刀的文件（`A+B`）只在它确实注册面的场合才需要细分；当前 `napi_registry`
        // 自身不注册面，故这里只需处理单刀与"包含"两种形态。
        let ok = file_knife == knife
            || file_knife
                .split('+')
                .any(|k| k.trim() == knife.as_str());
        if !ok {
            bad.push(format!(
                "{name}: 清单标 `{knife}`，但它所在的 {file}.rs 标 `{file_knife}`"
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "`[{MANIFEST_FILE}#surfaces]` 与 `#modules` 两张表打架:\n  {}",
        bad.join("\n  ")
    );
}

// ---------------------------------------------------------------
// 断言 10：仓内产物 == `full` 档的生成物
// ---------------------------------------------------------------

/// `index.d.ts` / `Index.ets` 是 `full` 档的**生成物**（§16.2 方案 A）。这里复跑
/// 生成脚本的 `--check`：它把清单 + `Cargo.toml` 展开成 `full` 档名字集，再与仓内
/// 两份文件逐字节比对。**生成逻辑只有一份实现**（脚本里），本门禁只认它的退出码。
#[test]
fn repo_artifacts_are_the_full_tier_output() {
    let out = python_command()
        .arg(GEN_SCRIPT)
        .arg("generate")
        .arg("--profile")
        .arg("full")
        .arg("--check")
        .current_dir(crate_root())
        .output()
        .unwrap_or_else(|e| {
            panic!("跑不了 `python3 {GEN_SCRIPT}`：{e}——本断言要它校验 d.ts/ets 与清单一致")
        });
    assert!(
        out.status.success(),
        "`{GEN_SCRIPT} generate --profile full --check` 未通过（rc={:?}）：\n{}\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
}

/// **逐档**校验生成器与门禁算出的是**同一个名字集**（§16.2 方案 A 的第二半：
/// `expected(档) == gen(档)`）。上一条只钉 `full`，这条钉四档——档位定义改了而
/// 生成脚本（`enabled_knives` 的闭包展开）没跟上、或反之，都会在这里红。
///
/// 生成脚本用 `names --profile X` 打印它算出的名字集（每行一个，按 d.ts 顺序），
/// 这里与 [`expected_names`] 比**集合相等**（顺序由 d.ts 定，不在本断言口径内）。
#[test]
fn generated_surfaces_match_every_tier() {
    let m = read_manifest();
    let f = read_features();
    let mut bad = Vec::new();
    for tier in TIERS {
        let out = python_command()
            .arg(GEN_SCRIPT)
            .arg("names")
            .arg("--profile")
            .arg(tier)
            .current_dir(crate_root())
            .output()
            .unwrap_or_else(|e| panic!("跑不了 `python3 {GEN_SCRIPT} names --profile {tier}`：{e}"));
        assert!(
            out.status.success(),
            "`{GEN_SCRIPT} names --profile {tier}` rc={:?}：\n{}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr),
        );
        let gen: BTreeSet<String> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let exp = expected_names(&m, &f, tier);
        if gen != exp {
            let only_gen: Vec<_> = gen.difference(&exp).cloned().collect();
            let only_exp: Vec<_> = exp.difference(&gen).cloned().collect();
            bad.push(format!(
                "`{tier}`: 生成器 {} 面 / 门禁期望 {} 面。仅生成器有 {only_gen:?}；仅期望有 {only_exp:?}",
                gen.len(),
                exp.len()
            ));
        }
    }
    assert!(bad.is_empty(), "逐档「期望集 == 生成集」不成立：\n  {}", bad.join("\n  "));
}

// ---------------------------------------------------------------
// 断言 11：底座定盘（§15.1 / §16.2）——底座模块恒在、不随档裁剪
//
// "底座"= `[modules]` 里标 `base` 的 8 个文件（helpers / error_codes / log /
// common / cleanup / sysop / tools / context_engine）。它们只触及 core 底座面，
// **任何档位都启用**，故三条：体内无 feature 门控、只依赖底座、注册行不挂 cfg。
// 这三条合起来就是"`l0` 档能编过"的结构性保证。
// ---------------------------------------------------------------

/// `[modules]` 里标 `base` 的文件名词干（已断言恰好 8 个）。
fn base_modules(m: &Manifest) -> BTreeSet<String> {
    let base: BTreeSet<String> = m
        .modules
        .iter()
        .filter(|(_, k)| k.as_str() == BASE_KNIFE)
        .map(|(f, _)| f.clone())
        .collect();
    assert_eq!(
        base.len(),
        8,
        "底座应是 8 个文件（§16.2），实测 {} 个: {base:?}——底座增删须同步改 §16.2 与本断言",
        base.len()
    );
    base
}

/// 底座文件体内零 `#[cfg(feature …)]`。
///
/// **`napi_cleanup.rs` 是唯一的例外**：它自己是底座（env 析构钩子恒要注册），但
/// 内容里逐刀 cfg 那 15 行 `clear_*` 调用（§15.3）——调用的排空函数随刀走，不 cfg
/// 就会在 `l0` 档引用不存在的模块。
#[test]
fn base_files_have_no_feature_cfg() {
    let m = read_manifest();
    let mut bad = Vec::new();
    for f in base_modules(&m) {
        if f == "napi_cleanup" {
            continue; // §15.3 的例外，见上
        }
        let path = crate_root().join("src").join(format!("{f}.rs"));
        let raw = fs::read_to_string(&path).unwrap_or_else(|e| panic!("读 {}: {e}", path.display()));
        let code = production_part(&strip_comments(&raw));
        if code.contains("cfg(feature") {
            bad.push(format!("{f}.rs：底座不得按档门控（任何档位都启用）"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// 底座文件不依赖任何**刀模块**（`crate::<刀模块>::`），唯一例外仍是
/// `napi_cleanup.rs`——它按 §15.3 逐刀 cfg 那些调用。
#[test]
fn base_files_only_depend_on_base() {
    let m = read_manifest();
    let base = base_modules(&m);
    let knives: Vec<&String> = m
        .modules
        .iter()
        .filter(|(_, k)| k.as_str() != BASE_KNIFE)
        .map(|(f, _)| f)
        .collect();

    let mut bad = Vec::new();
    for f in &base {
        if f == "napi_cleanup" {
            continue;
        }
        let path = crate_root().join("src").join(format!("{f}.rs"));
        let raw = fs::read_to_string(&path).unwrap_or_else(|e| panic!("读 {}: {e}", path.display()));
        let code = production_part(&strip_comments(&raw));
        for k in &knives {
            let needle = format!("crate::{k}::");
            if code.contains(&needle) {
                bad.push(format!("{f}.rs 引用了刀模块 `{k}`（{needle}）"));
            }
        }
    }
    assert!(
        bad.is_empty(),
        "底座不得依赖刀模块（否则非该档时编不过）：\n  {}\n\
         注：`napi_cleanup.rs` 的逐刀 `clear_*` 调用是 §15.3 的成文例外。",
        bad.join("\n  ")
    );
}

/// `lib.rs` 里底座模块的 `mod` 声明与注册行都不挂 `#[cfg(feature …)]`。
///
/// 判据是**紧邻上一行**：本仓的门控风格约定为"属性独占一行、紧贴被门控项"
/// （NB4–NB6 照此施工），故"上一行是不是 cfg 属性"就是"这一项是否被门控"。
#[test]
fn base_modules_are_registered_unconditionally() {
    let m = read_manifest();
    let path = crate_root().join("src").join("lib.rs");
    let src = fs::read_to_string(&path).unwrap_or_else(|e| panic!("读 {}: {e}", path.display()));
    let lines: Vec<&str> = src.lines().collect();
    // `#[cfg(feature = …)]` 属性的上一行判据
    let is_cfg_attr = |i: usize| -> bool {
        let mut j = i;
        while j > 0 {
            j -= 1;
            let t = lines[j].trim();
            if t.is_empty() {
                continue;
            }
            return t.starts_with("#[") && t.contains("cfg(feature");
        }
        false
    };

    let mut bad = Vec::new();
    for f in base_modules(&m) {
        // ① `mod X;` 声明行
        for (i, l) in lines.iter().enumerate() {
            if l.trim() == format!("mod {f};") && is_cfg_attr(i) {
                bad.push(format!("lib.rs:{} `mod {f};` 被 cfg 门控（底座恒在）", i + 1));
            }
        }
        // ② 注册语句行（`props.extend(crate::X::…)` / `props.push(crate::X::…)`）
        //    判据取**同一行**：底座各注册都是一行一句，而用"后三行窗口"会把
        //    上一刀的注册行当成下一刀的注册点（NB5 实测过这个假阳性）。
        for (i, l) in lines.iter().enumerate() {
            let t = l.trim_start();
            if !(t.starts_with("props.extend(") || t.starts_with("props.push(")) {
                continue;
            }
            if !l.contains(&format!("crate::{f}::")) {
                continue;
            }
            if is_cfg_attr(i) {
                bad.push(format!(
                    "lib.rs:{} 底座 `{f}` 的注册语句被 cfg 门控（底座恒在）",
                    i + 1
                ));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// ---------------------------------------------------------------
// 断言 12：随刀出图的模块**三处都挂该刀的 cfg**（§15.1 的第 1/2/3 点）
//
// 为什么必须由门禁钉：漏挂一处**在 host check 上完全看不出来**——`module_init` 是
// `#[cfg(target_env = "ohos")]`，而"某刀没被 cfg 掉"既不报错也不报警告（它只是照旧
// 编译、照旧注册）。只有真编 OHOS 窄档、或把"三处都挂了"写成断言，才拦得住。
//
// 风格约定（NB4 起施工照此）：**门控属性独占一行、紧贴被门控项**（≤3 行内），
// 且**一刀一模块**（跨两刀的文件须文件内细分，§15.4）。断言据此判"这一项是否被门控"。
// ---------------------------------------------------------------

/// `lines[i]` 之上 ≤3 行内是否出现 `#[cfg(feature = "k")]`。
fn gated_above(lines: &[&str], i: usize, k: &str) -> bool {
    let lo = i.saturating_sub(3);
    lines[lo..i]
        .iter()
        .any(|l| l.contains(&format!("cfg(feature = \"{k}\")")))
}

/// **尚未落 cfg 的刀**（NB4–NB6 逐批从这里划掉，NB6 后应为空）。
///
/// 之所以要这张"待办清单"而不是"只查已落刀的集合"：**部分挂 cfg 才是真 bug**——
/// 一处挂、两处不挂，host check 全绿（`module_init` 是 ohos-gated），OHOS 窄档却编不过。
/// 故两个方向都断言：名单内的刀**三处都不许挂**（挂了就该划掉），名单外的一律**三处全挂**。
///
/// 沿革：NB4 落三把叶子刀（plugin / memory / a2a_client）；**NB5 落八把**
/// （react_agent / controller_agent / models / tools / workflow / multi_agent +
/// **runner / duplex_agent**——后两把不是"重"在闭包上，而是**引用图强制**：它们
/// 引用了 NB5 已门控的 react/controller 刀，不同批门控会让 `l0` 编不过，见 §19 注）；
/// **NB6 落最后两把**（`store` / `a2a_server`，零刀间引用）⇒ **名单已空**，
/// 13 把刀全部落地，此后本断言回到"单向判"（名单外的刀三处全挂）。
const PENDING_KNIVES: &[&str] = &[];

#[test]
fn knife_modules_are_gated_by_their_knife() {
    let m = read_manifest();
    let lib_path = crate_root().join("src").join("lib.rs");
    let lib = fs::read_to_string(&lib_path).unwrap_or_else(|e| panic!("读 {}: {e}", lib_path.display()));
    let lib_lines: Vec<&str> = lib.lines().collect();
    let cln_path = crate_root().join("src").join("napi_cleanup.rs");
    let cln = fs::read_to_string(&cln_path).unwrap_or_else(|e| panic!("读 {}: {e}", cln_path.display()));
    let cln_lines: Vec<&str> = cln.lines().collect();

    // 一刀一文件：`[modules]` 里任何 "A+B" 形态的刀值都是跨刀文件，一律报（§15.4）——
    // NB5 已把当时唯一的跨刀文件 `napi_registry` 拆成 react / controller 两半。
    let multi: Vec<&String> = m
        .modules
        .iter()
        .filter(|(_, k)| k.contains('+'))
        .map(|(f, _)| f)
        .collect();
    assert!(
        multi.is_empty(),
        "出现跨刀文件 {multi:?}——按 §15.4 做文件内细分，别让一个文件属于两把刀"
    );

    let mut bad = Vec::new();
    let mut checked_mods = 0usize;
    let mut checked_regs = 0usize;
    for (module, knife) in &m.modules {
        if knife.as_str() == BASE_KNIFE {
            continue; // 底座恒在，不门控
        }
        let k = knife.as_str();
        let pending = PENDING_KNIVES.contains(&k);

        // ① `mod X;` 声明
        let needle = format!("mod {module};");
        let hits: Vec<usize> = lib_lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.trim() == needle)
            .map(|(i, _)| i)
            .collect();
        assert_eq!(hits.len(), 1, "lib.rs 里 `{needle}` 出现 {} 次", hits.len());
        checked_mods += 1;
        let gated_mod = gated_above(&lib_lines, hits[0], k);

        // ② 注册语句（`crate::X::…` 在 lib.rs 的每一次出现都必须是注册点）
        let reg_lines: Vec<usize> = lib_lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.contains(&format!("crate::{module}::")))
            .map(|(i, _)| i)
            .collect();
        checked_regs += reg_lines.len();
        let gated_regs: Vec<usize> = reg_lines
            .iter()
            .copied()
            .filter(|&i| !gated_above(&lib_lines, i, k))
            .collect();

        // ③ 清理语句
        let cln_lines_of: Vec<usize> = cln_lines
            .iter()
            .enumerate()
            .filter(|(_, l)| l.contains(&format!("crate::{module}::")))
            .map(|(i, _)| i)
            .collect();
        let gated_cln: Vec<usize> = cln_lines_of
            .iter()
            .copied()
            .filter(|&i| !gated_above(&cln_lines, i, k))
            .collect();

        let all_gated = gated_mod && gated_regs.is_empty() && gated_cln.is_empty();
        let none_gated = !gated_mod && gated_regs.len() == reg_lines.len() && gated_cln.len() == cln_lines_of.len();

        if pending {
            if !none_gated {
                bad.push(format!(
                    "`{k}` 已在 `PENDING_KNIVES` 里，但 {module} 已经有了 cfg（lib.rs:{} / 注册 {} 处 / 清理 {} 处）\
                     ——落刀就把这把刀从名单里划掉",
                    hits[0] + 1,
                    reg_lines.len() - gated_regs.len(),
                    cln_lines_of.len() - gated_cln.len(),
                ));
            }
        } else if !all_gated {
            if !gated_mod {
                bad.push(format!(
                    "lib.rs:{} `mod {module};` 未挂 `#[cfg(feature = \"{k}\")]`",
                    hits[0] + 1
                ));
            }
            for i in &gated_regs {
                bad.push(format!(
                    "lib.rs:{} 注册点 `crate::{module}::…` 未挂 `#[cfg(feature = \"{k}\")]`（漏挂 = 该刀在窄档里照样注册）",
                    i + 1
                ));
            }
            for i in &gated_cln {
                bad.push(format!(
                    "napi_cleanup.rs:{} 的 `{module}` 排空调用未挂 `#[cfg(feature = \"{k}\")]`",
                    i + 1
                ));
            }
        }
    }

    // 扫描面自检：别在空集上"通过"。
    assert!(
        checked_mods >= 21 && checked_regs >= 19,
        "扫描面自检失败：只核了 {checked_mods} 个 mod 声明 / {checked_regs} 个注册点"
    );
    assert!(bad.is_empty(), "随刀出图的模块三处都须挂该刀的 cfg：\n  {}", bad.join("\n  "));
}

// ---------------------------------------------------------------
// 断言 13：刀 → 刀的引用必须落在引用方的 feature 闭包内
//
// 为什么必须由门禁钉：`#[cfg]` 只把**注册与 mod 声明**切干净还不够——A 刀的文件体
// 里若 `use` 了 B 刀的模块，那么"只开 A 不开 B"的档位就编不过。这不是假设：
// NB5 实测出四条（`tools → react_agent` / `runner → react_agent, controller_agent`
// / `duplex_agent → react_agent`），另有反向一条 `controller_agent → runner`——
// 后者不是"补一条 feature 依赖"能解的（会与 `runner → controller_agent` 成对拉平
// 两把刀的边界），故把 `extract_controller_answer` / `…chunk_answer` 两函数
// **移进 `napi_controller_agent.rs`**：它们的两个对外面本就登记在
// controller_agent 刀下（`controllerExtractAnswer` / `controllerExtractChunkAnswer`），
// 机制跟着接口走（§7.2）。
//
// 判据：对每个**刀文件**，扫描它引用的其它刀模块；引用方开则该被引刀必须已在
// `Cargo.toml` 的 `[features]` 里随它一起打开（含传递）。
// ---------------------------------------------------------------

#[test]
fn knife_references_stay_inside_the_referencing_knife_closure() {
    let m = read_manifest();
    let features = read_features();
    let src_dir = crate_root().join("src");

    // 文件 → 刀（底座文件不在刀图里，天然恒在）。
    let knife_of: BTreeMap<&str, &str> = m
        .modules
        .iter()
        .filter(|(_, k)| k.as_str() != BASE_KNIFE)
        .map(|(f, k)| (f.as_str(), k.as_str()))
        .collect();

    // 每个模块文件引用的其它刀模块（剥注释 + 截断 test 段，防散文误报）。
    let mut refs: BTreeMap<String, BTreeSet<String>> = BTreeMap::new(); // 被引文件 → 引用方文件
    for (file, _) in &knife_of {
        let path = src_dir.join(format!("{file}.rs"));
        let raw = fs::read_to_string(&path).unwrap_or_else(|e| panic!("读 {}: {e}", path.display()));
        let code = production_part(&strip_comments(&raw));
        for (other, _) in &knife_of {
            if other != file && code.contains(&format!("crate::{other}::")) {
                refs.entry((*other).to_string()).or_default().insert((*file).to_string());
            }
        }
    }

    let mut bad = Vec::new();
    for (target, users) in &refs {
        let target_knife = knife_of[target.as_str()];
        for user in users {
            let user_knife = knife_of[user.as_str()];
            // 刀内互引（如 react_agent 的三个文件互用）永远合法。
            if user_knife == target_knife {
                continue;
            }
            let closure = enabled_knives(&features, user_knife);
            if !closure.contains(target_knife) {
                bad.push(format!(
                    "`{user}.rs`（刀 `{user_knife}`）引用了 `{target}.rs`（刀 `{target_knife}`），\
                     但 `{user_knife}` 的 feature 闭包不含 `{target_knife}`——窄档只开 `{user_knife}` 时编不过。\
                     解法：`Cargo.toml` 里 `{user_knife} = [ …, \"{target_knife}\" ]`，\
                     或把这些类型搬进底座 / 引用方自己的刀"
                ));
            }
        }
    }
    // 扫描面自检：至少应看到 `runner → callback_tool` 这类已知边，别在空图上通过。
    assert!(!refs.is_empty(), "扫描面自检失败：一条刀间引用都没扫到");
    assert!(bad.is_empty(), "刀间引用越出闭包：\n  {}", bad.join("\n  "));
}

// ---------------------------------------------------------------
// 断言 6：B 类错误码常量集中
// ---------------------------------------------------------------

#[test]
fn b_class_codes_live_only_in_the_central_module() {
    let src_dir = crate_root().join("src");
    let mut files = Vec::new();
    rs_files(&src_dir, &mut files);
    let mut stray = Vec::new();
    for f in &files {
        let fname = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        if fname == B_CLASS_CENTRAL_MODULE {
            continue;
        }
        let raw = fs::read_to_string(f).unwrap_or_else(|e| panic!("读 {}: {e}", f.display()));
        let code = production_part(&strip_comments(&raw));
        for needle in ["const ERR_", "static ERR_"] {
            if code.contains(needle) {
                stray.push(format!("{} 出现 `{needle}`", f.display()));
            }
        }
    }
    assert!(
        stray.is_empty(),
        "B 类错误码常量必须只定义在 `{B_CLASS_CENTRAL_MODULE}`（spec §7.4）:\n  {}",
        stray.join("\n  ")
    );
}

// ---------------------------------------------------------------
// 断言 7：注册表排空（spec §8.3）
// ---------------------------------------------------------------

#[test]
fn every_registry_is_drained_by_cleanup() {
    let cleanup_path = crate_root().join("src").join("napi_cleanup.rs");
    let cleanup = fs::read_to_string(&cleanup_path)
        .unwrap_or_else(|e| panic!("读 {}: {e}", cleanup_path.display()));

    let drains = clear_fn_names();
    // 下界只是「扫描面没走偏」的下限（B01 时 8 个；B07 起 14 个）。真正的不变量是
    // 下面那条：每个排空函数都必须被 napi_cleanup.rs 调用。
    assert!(
        drains.len() >= 8,
        "扫描面自检失败：只找到 {} 个 `fn clear_*`（远少于各模块已注册的排空函数）",
        drains.len()
    );
    let undrained: Vec<_> = drains
        .iter()
        .filter(|n| !cleanup.contains(n.as_str()))
        .cloned()
        .collect();
    assert!(
        undrained.is_empty(),
        "以下注册表排空函数未被 napi_cleanup.rs 调用（env 析构时不会释放）: {undrained:?}"
    );
}
