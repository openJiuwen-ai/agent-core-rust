//! L0 常驻内存探针 —— 门禁用的独立包
//!   《jiuwen-core-feature切分-方案与计划》§7.3 ③ / §8-7 / §5.4
//!
//! # 为什么单独一个包
//! 要量**真 l0 的常驻内存**，探针必须**只**链接 core 的 `l0` 档。core 自己的
//! test / example / bench 目标都做不到：core 的 dev-dependency `jiuwen_ctx` 钉
//! `features = ["full"]`，resolver 2 会把它的 feature demand 并进**任何** core 目标
//! （§6 P3 行注 / 修订二十三）⇒ 那些目标恒是全量面。本包因此**自成 workspace**
//! （根 manifest 的 `[workspace] exclude` 列了它），只钉 `features = ["l0"]`。
//!
//! # 量什么（三段 `VmRSS`，读 `/proc/self/status`，口径同方案 §2.5）
//!   ① **进程基线**：静态闭包已链接、尚未起运行时。与 §2.5 的「空进程 2.6MB」同口径
//!      （`.text`/`.rodata` 是只读映射，只计已触页）。
//!   ② **+ tokio 运行时**（4 worker）。§5.4 把它列为「待实测」项之一。
//!   ③ **+ 一段合成对话**：`ContextEngine` → `ModelContext`，逐条 `add_message`
//!      （走真实处理器流水线 + 历史窗口）。**这一项是 §5.4 点名的「主要可控变量」**
//!      （token 预算 × 消息数 × 结构体开销）。条数与单条字节数由环境变量调：
//!      `L0_PROBE_MESSAGES`（默认 500）、`L0_PROBE_MSG_BYTES`（默认 4096）。
//!
//! 末值（③）即门禁断言项：**≤ 128MB**（§5.4 / §8-11 拍板）。超线即退出码 1；
//! `L0_PROBE_NO_ASSERT=1` 只打印不断言（用于采基线）。
//!
//! # 有意不做的两件事（说清楚边界，不假装覆盖）
//!   * **一轮 ReAct 的模型往返**：需要真 LLM 端点，CI 离线跑不了。故 `reqwest`/`rustls`
//!     的连接池与缓冲（§5.4 的「数 MB」项）**不在**本探针内。
//!   * **tiktoken**：l0 档**不含** `tokenizer-tiktoken`（§3.4 硬约束 2），本探针按设计
//!     量不到它；单例化回归由 core 内既有用例 `bpe_table_is_shared_per_tokenizer_name`
//!     （`single_agent/runtime/budget.rs`，P0.5）把守，门禁脚本另跑它（§7.3 ④）。

use std::env;

/// §5.4 / §8-11：L0 常驻 RSS 绝对上限（MiB）。
const LIMIT_MIB: f64 = 128.0;

/// 读 `/proc/self/status` 的 `VmRSS`（kB）。Linux 口径，与方案 §2.5 探针一致。
fn vm_rss_kb() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            if let Some(kb) = rest.split_whitespace().next() {
                return kb.parse().unwrap_or(0);
            }
        }
    }
    0
}

fn report(tag: &str) -> f64 {
    let kb = vm_rss_kb();
    let mib = kb as f64 / 1024.0;
    println!("{tag:<44} VmRSS = {mib:8.2} MiB");
    mib
}

fn main() {
    let messages: usize = env::var("L0_PROBE_MESSAGES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(500);
    let msg_bytes: usize = env::var("L0_PROBE_MSG_BYTES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4096);
    let do_assert = env::var("L0_PROBE_NO_ASSERT").is_err();

    println!("== L0 常驻内存探针（core features = [\"l0\"]）==");
    println!(
        "参数：messages = {messages}，每条 {msg_bytes} 字节；上限 {LIMIT_MIB:.0} MiB\n",
    );

    let base = report("① 进程基线（已链接 l0 闭包）");

    let rt = tokio::runtime::Runtime::new().expect("build tokio runtime");
    report("② + tokio 运行时（multi-thread）");

    let after = rt.block_on(async {
        use openjiuwen_core::context::{ContextEngine, ContextEngineConfig};
        use openjiuwen_core::models::BaseMessage;

        let mut engine = ContextEngine::new(ContextEngineConfig::default());
        let mut ctx = engine.create_context("l0-probe");

        let filler = "lorem ipsum dolor sit amet ".repeat(msg_bytes / 27 + 1);
        for i in 0..messages {
            let is_user = i % 2 == 0;
            ctx.add_message(BaseMessage {
                role: if is_user { "user" } else { "assistant" }.into(),
                content: serde_json::Value::String(format!(
                    "[{i}] {}",
                    &filler[..msg_bytes.min(filler.len())]
                )),
                name: None,
                tool_call_id: None,
                tool_calls: None,
                reasoning_content: None,
                metadata: None,
            })
            .await;
        }
        let held = ctx.get_messages().len();
        let mib = report("③ + 合成对话（真实处理器流水线 + 历史窗口）");
        println!("   （会话内留存消息数：{held}）");
        mib
    });

    println!();
    println!(
        "增量：基线 → 末值 {:+.2} MiB（基线 {base:.2}）",
        after - base
    );

    if !do_assert {
        println!("（L0_PROBE_NO_ASSERT=1：只采样，不断言）");
        return;
    }
    if after > LIMIT_MIB {
        eprintln!(
            "✗ L0 RSS 超线：{after:.2} MiB > {LIMIT_MIB:.0} MiB（§5.4 预算）"
        );
        std::process::exit(1);
    }
    println!("✓ L0 RSS {after:.2} MiB ≤ {LIMIT_MIB:.0} MiB（余量 {:.1}%）", (1.0 - after / LIMIT_MIB) * 100.0);
}
