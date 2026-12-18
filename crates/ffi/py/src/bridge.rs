//! 异步桥接：caller loop 捕获与作用域、Rust → Python 协程等待、取消与超时。
//!
//! - Python → Rust：异步入口在 Tokio 上执行，在调用方事件循环交付结果；
//! - Rust → Python：把协程投递到 caller loop（`schedule_on_loop`），
//!   用 `add_done_callback` 回写 `oneshot`，**不**在 Tokio worker 上同步等待
//!   `concurrent.futures.Future.result()`；
//! - caller loop 按次传入并用 [`tokio::task_local!`] 绑定到当次异步调用，
//!   **不**存全局单例（pytest-asyncio 每个用例新建 loop，全局单例会撞
//!   `Event loop is closed`）；
//! - 超时 / 取消：外层 future 被丢弃时取消 Python 侧 future，使
//!   `tokio::time::timeout` 真正生效；
//! - 无 caller loop：显式降级到独立线程 + 专用 loop（[`await_python_without_loop`]），
//!   不支持绑定主 loop 的对象（`httpx.AsyncClient`、`asyncio.Lock` 等）；
//! - `task_local!` **不跨 `spawn_blocking` / `spawn` 自动传播**：进入这类调用前
//!   必须先用 [`current_caller_loop`] 读出并 clone 进闭包。

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use openjiuwen_core::common::exception::{BaseError, StatusCode};
use pyo3::exceptions::{PyRuntimeError, PyStopAsyncIteration};
use pyo3::prelude::*;
use pyo3::types::{PyCFunction, PyDict, PyTuple};
use tokio::sync::{oneshot, RwLock};

use crate::errors::py_err_to_base_error;
use crate::util::block;

tokio::task_local! {
    /// 当次 FFI 调用所属的 Python 事件循环（`asyncio.AbstractEventLoop`）。
    static CALLER_LOOP: PyObject;
    /// 当次 FFI 调用启动时捕获的 Python `contextvars.Context`。
    static CALLER_CONTEXT: PyObject;
}

/// 在当前异步调用作用域内绑定 caller loop。
///
/// `None` 表示同步调用方（没有运行中的事件循环），此时嵌套调用拿不到 loop，
/// 需要走 [`await_python_without_loop`] 显式降级。
pub async fn with_caller_loop<F, T>(loop_obj: Option<PyObject>, fut: F) -> T
where
    F: Future<Output = T>,
{
    match loop_obj {
        Some(loop_obj) => CALLER_LOOP.scope(loop_obj, fut).await,
        None => fut.await,
    }
}

/// 在当前异步调用作用域内同时绑定 caller loop 与 caller `contextvars.Context`。
pub async fn with_caller_loop_and_context<F, T>(
    loop_obj: Option<PyObject>,
    caller_context: Option<PyObject>,
    fut: F,
) -> T
where
    F: Future<Output = T>,
{
    match caller_context {
        Some(ctx) => {
            CALLER_CONTEXT
                .scope(ctx, with_caller_loop(loop_obj, fut))
                .await
        }
        None => with_caller_loop(loop_obj, fut).await,
    }
}

/// 读取当前作用域绑定的 caller loop。
///
/// 在进入 `tokio::task::spawn_blocking` / `tokio::task::spawn` 之前必须先读出，
/// 并把 clone 移进闭包——`task_local!` 不会自动传播到新任务。
pub fn current_caller_loop() -> Option<PyObject> {
    CALLER_LOOP
        .try_with(|loop_obj| Python::with_gil(|py| loop_obj.clone_ref(py)))
        .ok()
}

/// 读取当前作用域捕获的 caller `contextvars.Context`（若存在）。
pub fn current_caller_context() -> Option<PyObject> {
    CALLER_CONTEXT
        .try_with(|ctx| Python::with_gil(|py| ctx.clone_ref(py)))
        .ok()
}

/// 基于 caller `contextvars.Context` 浅拷贝一份隔离上下文（用于单次工具调用或单次 invoke）。
pub fn copy_caller_context(py: Python<'_>) -> PyResult<PyObject> {
    if let Some(base) = current_caller_context() {
        return Ok(base.bind(py).call_method0("copy")?.unbind());
    }
    Ok(py
        .import_bound("contextvars")?
        .call_method0("copy_context")?
        .unbind())
}

/// 返回 Python 协程。首次 await 时获取当前 loop，避免占用默认线程池等待回调。
pub(crate) fn into_coroutine(
    py: Python<'_>,
    future: impl Future<Output = PyResult<PyObject>> + Send + 'static,
) -> PyResult<PyObject> {
    into_coroutine_with_cancel(py, future, None)
}

/// 需要异步收尾的调用提供取消通知，由 Python 等待原任务退出后再传播取消。
pub(crate) fn into_coroutine_with_cancel(
    py: Python<'_>,
    future: impl Future<Output = PyResult<PyObject>> + Send + 'static,
    cancel: Option<Box<dyn Fn() + Send + Sync>>,
) -> PyResult<PyObject> {
    let cooperative = cancel.is_some();
    let pending = Mutex::new(Some((future, cancel)));
    let start = PyCFunction::new_closure_bound(
        py,
        None,
        None,
        move |args: &Bound<'_, PyTuple>, _| -> PyResult<PyObject> {
            let py = args.py();
            let (loop_obj, finish, caller_ctx): (PyObject, PyObject, Option<PyObject>) =
                if args.len() >= 3 {
                    let (l, f, c): (PyObject, PyObject, PyObject) = args.extract()?;
                    (l, f, Some(c))
                } else {
                    let (l, f): (PyObject, PyObject) = args.extract()?;
                    (l, f, None)
                };
            let (work, cancel) = pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
                .ok_or_else(|| PyRuntimeError::new_err("coroutine already started"))?;
            let runtime = crate::runtime::runtime();
            let task = runtime.spawn(with_caller_loop_and_context(
                Some(loop_obj.clone_ref(py)),
                caller_ctx,
                work,
            ));
            let handle = task.abort_handle();
            // 观察 JoinError，避免 Rust 任务异常退出后 Python 一直等待。
            runtime.spawn(async move {
                let result = match task.await {
                    Ok(result) => result,
                    Err(error) if error.is_cancelled() => return,
                    Err(error) => Err(PyRuntimeError::new_err(error.to_string())),
                };
                Python::with_gil(|py| {
                    let (value, error) = match result {
                        Ok(value) => (value, py.None()),
                        Err(error) => (py.None(), error.into_value(py).into_any()),
                    };
                    // 调用方可能已取消并关闭了 loop。
                    let _ = loop_obj
                        .bind(py)
                        .call_method1("call_soon_threadsafe", (finish, value, error));
                });
            });
            let abort = PyCFunction::new_closure_bound(py, None, None, move |_, _| {
                if let Some(cancel) = &cancel {
                    cancel();
                } else {
                    handle.abort();
                }
            })?;
            Ok(abort.into_any().unbind())
        },
    )?;
    Ok(py
        .import_bound("openjiuwen_py._bridge")?
        .call_method1("run_on_runtime", (start, cooperative))?
        .unbind())
}

/// 取消守卫：外层 future 被丢弃（超时 / 取消）时取消 Python 侧 future。
struct CancelOnDrop {
    future: PyObject,
    completed: bool,
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if self.completed {
            return;
        }
        Python::with_gil(|py| {
            // 取消失败无需上报：外层已经放弃等待。
            let _ = self.future.bind(py).call_method0("cancel");
        });
    }
}

/// 把任意 awaitable 归一成协程，供 Python 事件循环创建任务。
fn wrap_awaitable(py: Python<'_>, awaitable: &Bound<'_, PyAny>) -> PyResult<PyObject> {
    let inspect = py.import_bound("inspect")?;
    if inspect
        .call_method1("iscoroutine", (awaitable,))?
        .is_truthy()?
    {
        return Ok(awaitable.clone().unbind());
    }
    let bridge = py.import_bound("openjiuwen_py._bridge")?;
    Ok(bridge.call_method1("await_any", (awaitable,))?.unbind())
}

/// 把 awaitable 投递到**指定** loop（可选绑定指定 `contextvars.Context`）并等待结果。
async fn await_python_on_loop_in_context(
    awaitable: PyObject,
    loop_obj: PyObject,
    py_context: Option<PyObject>,
) -> PyResult<PyObject> {
    let (tx, rx) = oneshot::channel::<PyResult<PyObject>>();
    let tx = Arc::new(Mutex::new(Some(tx)));

    let mut guard = Python::with_gil(|py| -> PyResult<CancelOnDrop> {
        let coroutine = wrap_awaitable(py, awaitable.bind(py))?;
        let future = py
            .import_bound("openjiuwen_py._bridge")?
            .call_method1(
                "schedule_on_loop",
                (loop_obj.bind(py), coroutine.bind(py), py_context),
            )?
            .unbind();

        let sender = Arc::clone(&tx);
        // Future 自身持有回调，只能从回调入参取结果，避免 Rust 闭包反向强引用它。
        let callback = PyCFunction::new_closure_bound(
            py,
            None,
            None,
            move |args: &Bound<'_, PyTuple>, _kwargs| -> PyResult<()> {
                let result = args
                    .get_item(0)?
                    .call_method0("result")
                    .map(|value| value.unbind());
                if let Ok(mut slot) = sender.lock() {
                    if let Some(tx) = slot.take() {
                        let _ = tx.send(result);
                    }
                }
                Ok(())
            },
        )?;
        future
            .bind(py)
            .call_method1("add_done_callback", (callback,))?;

        Ok(CancelOnDrop {
            future,
            completed: false,
        })
    })?;

    let result = rx.await;
    guard.completed = true;
    match result {
        Ok(result) => result,
        Err(_) => Err(PyRuntimeError::new_err(
            "python coroutine bridge was dropped before completion",
        )),
    }
}

async fn await_python_on_loop(awaitable: PyObject, loop_obj: PyObject) -> PyResult<PyObject> {
    await_python_on_loop_in_context(awaitable, loop_obj, None).await
}

/// 在 Tokio 任务中等待一个 Python awaitable（协程 / future / `__await__` 对象）。
///
/// 结果通过 `add_done_callback` 异步回写，等待期间不持有 GIL、不占用 Tokio
/// worker；外层 future 被丢弃时会取消 Python 侧 future。
///
/// # Errors
///
/// - 当前作用域没有绑定 caller loop；
/// - 协程本身抛出异常（保留原始 Python 异常对象）；
/// - 桥接通道被提前丢弃。
pub async fn await_python_awaitable(awaitable: PyObject) -> PyResult<PyObject> {
    let loop_obj = current_caller_loop().ok_or_else(|| {
        PyRuntimeError::new_err(
            "no caller event loop is bound for this call: invoke the FFI from an async \
             wrapper or use the explicit *_sync entry point",
        )
    })?;
    await_python_on_loop(awaitable, loop_obj).await
}

// 后台线程持有读锁直到退出 with_gil。解释器退出时用写锁等待所有读锁释放，
// 避免 Python 的 finally 已通知调用方、线程仍在释放 GIL 时开始解释器终结。
static FALLBACK_WORKERS: RwLock<()> = RwLock::const_new(());

#[pyfunction]
fn drain_fallback_workers(py: Python<'_>) {
    if FALLBACK_WORKERS.try_write().is_ok() {
        return;
    }
    // 不配合取消的用户协程不能永久阻止进程退出。
    block(py, async {
        let _ =
            tokio::time::timeout(std::time::Duration::from_secs(2), FALLBACK_WORKERS.write()).await;
    });
}

/// 同一个生成器始终使用同一个 loop。同步入口也通过线程安全的 Future
/// 投递任务，使 Rust 超时丢弃 future 时能取消对应的 Python 协程。
struct AwaitRunner {
    loop_obj: PyObject,
    worker: Option<tokio::task::JoinHandle<()>>,
}

impl AwaitRunner {
    /// 优先复用调用方 loop，没有时为本次调用创建专用 loop。
    fn new() -> PyResult<Self> {
        if let Some(loop_obj) = current_caller_loop() {
            return Ok(Self {
                loop_obj,
                worker: None,
            });
        }
        warn_fallback_once();
        Self::dedicated()
    }

    fn dedicated() -> PyResult<Self> {
        let active = FALLBACK_WORKERS
            .try_read()
            .map_err(|_| PyRuntimeError::new_err("Python event loops are shutting down"))?;
        Python::with_gil(|py| {
            let loop_obj = py
                .import_bound("asyncio")?
                .call_method0("new_event_loop")?
                .unbind();
            let run = py
                .import_bound("openjiuwen_py._bridge")?
                .getattr("run_fallback_loop")?
                .unbind();
            let worker_loop = loop_obj.clone_ref(py);
            let worker = crate::runtime::runtime().spawn_blocking(move || {
                let _active = active;
                Python::with_gil(|py| {
                    if let Err(err) = run.bind(py).call1((worker_loop,)) {
                        err.write_unraisable_bound(py, None);
                    }
                });
            });
            Ok(Self {
                loop_obj,
                worker: Some(worker),
            })
        })
    }

    /// 将协程投递到本次调用的事件循环。
    async fn await_(&self, awaitable: PyObject) -> PyResult<PyObject> {
        let loop_obj = Python::with_gil(|py| self.loop_obj.clone_ref(py));
        await_python_on_loop(awaitable, loop_obj).await
    }

    fn close_generator(&self, generator: &PyObject, context: Option<&PyObject>) {
        Python::with_gil(|py| {
            if let Ok(schedule) = py
                .import_bound("openjiuwen_py._bridge")
                .and_then(|m| m.getattr("schedule_aclose"))
            {
                let _ = self.loop_obj.bind(py).call_method1(
                    "call_soon_threadsafe",
                    (schedule, generator.clone_ref(py), context),
                );
            }
        });
    }

    /// 先请求停止，再把等待权交给仍能异步等待的调用方。取消时 Drop 只发通知。
    fn stop(&mut self) -> Option<tokio::task::JoinHandle<()>> {
        let worker = self.worker.take()?;
        Python::with_gil(|py| {
            let loop_obj = self.loop_obj.bind(py);
            if let Ok(stop) = loop_obj.getattr("stop") {
                let _ = loop_obj.call_method1("call_soon_threadsafe", (stop,));
            }
        });
        Some(worker)
    }
}

impl Drop for AwaitRunner {
    fn drop(&mut self) {
        self.stop();
    }
}

/// async generator 清理守卫：无论正常结束、出错还是任务被 abort，都尝试 `aclose()`。
///
/// 生成器在 core 侧被丢弃时不会自动清理（要等 CPython 的异步生成器终结器，而它在
/// 自己创建 / 最后一个使用的 loop 上排队——那个 loop 可能已经关闭）。这里在 Drop 里
/// 主动排队关闭生成器，专用 loop 的退出清理由所属线程执行。
struct GeneratorGuard<'a> {
    runner: &'a AwaitRunner,
    generator: PyObject,
    context: Option<PyObject>,
}

impl Drop for GeneratorGuard<'_> {
    fn drop(&mut self) {
        self.runner
            .close_generator(&self.generator, self.context.as_ref());
    }
}

/// 在同一事件循环上拉取工具或模型分片，并在交付终态前等待专用循环收尾。
///
/// # Errors
///
/// 返回迭代或分片处理的首个错误。任务被取消时守卫仍会投递关闭请求。
pub(crate) async fn consume_generator(
    generator: PyObject,
    status: StatusCode,
    on_chunk: impl FnMut(PyObject) -> Result<(), BaseError>,
) -> Result<(), BaseError> {
    consume_generator_in_context(generator, status, None, on_chunk).await
}

/// 在同一 Python 上下文中拉取生成器的所有分片，保留跨 yield 的 ContextVar。
pub(crate) async fn consume_generator_in_context(
    generator: PyObject,
    status: StatusCode,
    context: Option<PyObject>,
    mut on_chunk: impl FnMut(PyObject) -> Result<(), BaseError>,
) -> Result<(), BaseError> {
    let mut runner = AwaitRunner::new().map_err(|err| py_err_to_base_error(&err, status))?;
    let guard = GeneratorGuard {
        runner: &runner,
        generator,
        context,
    };
    let result = loop {
        let next = Python::with_gil(|py| {
            if let Some(ctx) = &guard.context {
                let method = guard.generator.getattr(py, "__anext__")?;
                ctx.call_method1(py, "run", (method,))
            } else {
                guard.generator.call_method0(py, "__anext__")
            }
        });
        let item = match next {
            Ok(next) => {
                let (loop_obj, context) = Python::with_gil(|py| {
                    (
                        runner.loop_obj.clone_ref(py),
                        guard.context.as_ref().map(|ctx| ctx.clone_ref(py)),
                    )
                });
                await_python_on_loop_in_context(next, loop_obj, context).await
            }
            Err(err) => Err(err),
        };
        match item {
            Ok(value) => {
                if let Err(error) = on_chunk(value) {
                    break Err(error);
                }
            }
            Err(err) if Python::with_gil(|py| err.is_instance_of::<PyStopAsyncIteration>(py)) => {
                break Ok(());
            }
            Err(err) => break Err(py_err_to_base_error(&err, status)),
        }
    };
    // 同一线程依次投递 aclose 和 stop，专用循环会等待清理任务并关闭自身。
    // 调用方的循环不归桥接层所有，不能停止它或等待其退出。
    drop(guard);
    if let Some(worker) = runner.stop() {
        let _ = worker.await;
    }
    result
}

/// 同步调用可调用对象，**不**等待返回的 awaitable（用于取回 async generator）。
pub fn call_python_nowait(
    callable: PyObject,
    args: Vec<PyObject>,
    kwargs: Option<PyObject>,
) -> PyResult<PyObject> {
    call_python_nowait_in_context(callable, args, kwargs, None)
}

/// 在给定上下文中创建协程或异步生成器，不等待其结果。
pub(crate) fn call_python_nowait_in_context(
    callable: PyObject,
    args: Vec<PyObject>,
    kwargs: Option<PyObject>,
    context: Option<&PyObject>,
) -> PyResult<PyObject> {
    Python::with_gil(|py| {
        let kwargs_dict = match kwargs {
            Some(kwargs) => Some(kwargs.bind(py).downcast::<PyDict>()?.clone()),
            None => None,
        };
        let out = if let Some(ctx) = context {
            let tuple = PyTuple::new_bound(
                py,
                std::iter::once(callable).chain(args).collect::<Vec<_>>(),
            );
            ctx.bind(py)
                .call_method("run", tuple, kwargs_dict.as_ref())?
        } else {
            callable
                .bind(py)
                .call(PyTuple::new_bound(py, args), kwargs_dict.as_ref())?
        };
        Ok(out.unbind())
    })
}

/// task_local 缺失时降级到专用 loop，并发一次 Python warning（不静默降级）。
///
/// core 内部 `tokio::spawn` / `spawn_blocking` 不会传播 `task_local!`，因此
/// Tool / Rail / Model 桥接在 core 派生的任务里可能读不到 caller loop。
#[allow(dead_code)]
pub async fn await_python_awaitable_or_fallback(awaitable: PyObject) -> PyResult<PyObject> {
    if current_caller_loop().is_some() {
        return await_python_awaitable(awaitable).await;
    }
    warn_fallback_once();
    await_python_without_loop(awaitable).await
}

fn warn_fallback_once() {
    static WARNED: AtomicBool = AtomicBool::new(false);
    if WARNED.swap(true, Ordering::Relaxed) {
        return;
    }
    Python::with_gil(|py| {
        let warnings = match py.import_bound("warnings") {
            Ok(module) => module,
            Err(_) => return,
        };
        let category = match py
            .import_bound("builtins")
            .and_then(|m| m.getattr("RuntimeWarning"))
        {
            Ok(category) => category,
            Err(_) => return,
        };
        let _ = warnings.call_method1(
            "warn",
            (
                "openjiuwen_py: no caller event loop is bound for this call; falling back to a dedicated event loop. Objects bound to the \
                 caller loop (httpx.AsyncClient, asyncio.Lock/Queue/Event) will fail.",
                category,
            ),
        );
    });
}

/// 无 caller loop 时的显式降级：独立线程 + 专用 loop 跑完协程。
///
/// 绑定主 loop 的对象（`httpx.AsyncClient`、`asyncio.Lock/Queue/Event`、
/// `create_task` 产生的任务）在该路径下会报 `attached to a different loop`，
/// 调用方应优先走带 caller loop 的异步入口。
#[allow(dead_code)]
pub async fn await_python_without_loop(awaitable: PyObject) -> PyResult<PyObject> {
    AwaitRunner::dedicated()?.await_(awaitable).await
}

/// 在可选 `contextvars.Context` 中调用 Python 可调用对象；返回 awaitable 时在同一 Context 上等待。
pub async fn call_python_in_context(
    callable: PyObject,
    args: Vec<PyObject>,
    kwargs: Option<PyObject>,
    py_context: Option<PyObject>,
) -> PyResult<PyObject> {
    let result = call_python_nowait_in_context(callable, args, kwargs, py_context.as_ref())?;
    let is_awaitable = Python::with_gil(|py| {
        py.import_bound("inspect")?
            .call_method1("isawaitable", (result.bind(py),))?
            .is_truthy()
    })?;

    if is_awaitable {
        if let Some(loop_obj) = current_caller_loop() {
            await_python_on_loop_in_context(result, loop_obj, py_context).await
        } else {
            warn_fallback_once();
            let runner = AwaitRunner::dedicated()?;
            let loop_obj = Python::with_gil(|py| runner.loop_obj.clone_ref(py));
            await_python_on_loop_in_context(result, loop_obj, py_context).await
        }
    } else {
        Ok(result)
    }
}

/// 调用 Python 可调用对象；返回 awaitable 时在 caller loop 上等待。
///
/// Tool / Model / Rail 桥接统一走这里。
///
/// 同步返回值直接在当前 Tokio 线程上执行（持 GIL），因此长耗时的同步 Python
/// 代码应由调用方自行放进 `asyncio.to_thread`。
pub async fn call_python(
    callable: PyObject,
    args: Vec<PyObject>,
    kwargs: Option<PyObject>,
) -> PyResult<PyObject> {
    call_python_in_context(callable, args, kwargs, None).await
}

/// 内部测试入口：验证 caller loop 绑定 + Rust → Python 协程等待 + 超时取消。
///
/// 必须在**非事件循环线程**上调用（Python 包装层用 `asyncio.to_thread`），
/// 否则会阻塞等待自己所在 loop 上的协程而死锁。
#[pyfunction]
#[pyo3(signature = (awaitable, loop_obj, timeout=None))]
fn _bridge_await(
    py: Python<'_>,
    awaitable: PyObject,
    loop_obj: PyObject,
    timeout: Option<f64>,
) -> PyResult<PyObject> {
    let future = with_caller_loop(Some(loop_obj), async move {
        match timeout {
            Some(seconds) => {
                let duration = std::time::Duration::from_secs_f64(seconds.max(0.0));
                match tokio::time::timeout(duration, await_python_awaitable(awaitable)).await {
                    Ok(result) => result,
                    // 超时丢弃内层 future，CancelOnDrop 负责取消 Python 侧 future。
                    Err(_) => Err(pyo3::exceptions::PyTimeoutError::new_err(
                        "python awaitable timed out",
                    )),
                }
            }
            None => await_python_awaitable(awaitable).await,
        }
    });
    block(py, future)
}

/// 内部测试入口：验证同步调用方（无 caller loop）的显式降级路径。
#[pyfunction]
fn _bridge_await_without_loop(py: Python<'_>, awaitable: PyObject) -> PyResult<PyObject> {
    // 先在 Python 调用线程创建专用循环，覆盖尚未进入 Tokio 上下文的路径。
    let runner = AwaitRunner::dedicated()?;
    block(py, runner.await_(awaitable))
}

pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.py()
        .import_bound("atexit")?
        .call_method1("register", (wrap_pyfunction!(drain_fallback_workers, m)?,))?;
    m.add_function(wrap_pyfunction!(_bridge_await, m)?)?;
    m.add_function(wrap_pyfunction!(_bridge_await_without_loop, m)?)?;
    Ok(())
}
