# react_loop

位于 `openjiuwen-core/src/react_loop` 的共享异步循环驱动，供 Single Agent 和 Duplex Agent 使用。当前作为 core 内部模块维护，不单独拆分 crate；驱动实现本身仅使用 Rust 标准库。

驱动负责迭代预算、恢复起点、提前结束、错误传播以及向调用方交还状态。调用方提供一次 ReAct 迭代的适配函数，在函数中组织模型调用、工具执行和生命周期回调。

```rust
use openjiuwen_core::react_loop::ReActLoop;

async fn example() -> Result<(), &'static str> {
    let result = ReActLoop::run(0..5, Vec::new(), |mut history, round| async move {
        history.push(round);
        // 实际适配器在这里执行模型/工具调用。
        let answer = (round == 1).then_some("finished");
        Ok::<_, &'static str>((history, answer))
    }).await?;
    assert_eq!(result.output, Some("finished"));
    assert_eq!(result.state, vec![0, 1]);
    Ok(())
}
```

`output == None` 表示预算耗尽；状态仍然返回给适配器，用于持久化、收尾和生命周期回调。错误立即向上传播。取消通过丢弃 Future 完成，不创建后台任务。

本模块是循环驱动层。模型/工具端口、消息类型以及宿主适配器继续由 `openjiuwen-core` 提供。crate 内调用路径保持为 `crate::react_loop::ReActLoop`。

```powershell
cargo check -p openjiuwen-core
cargo test -p openjiuwen-core --lib react_loop::tests::
```
