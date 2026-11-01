//! rail 执行器：`RailOutcome` / `RailError` / `RailExecutor`。

use super::agent_callback_context::AgentCallbackContext;
use super::agent_callback_event::AgentCallbackEvent;
use super::agent_callback_firer::AgentCallbackFirer;

// ---------------------------------------------------------------------------
// RailExecutor
// ---------------------------------------------------------------------------

/// Rail execution outcome. Mirrors Java's `Optional<T>` return from
/// `RailExecutor.execute` — `Skipped` is the `Optional.empty()` case (force-
/// finish requested before the body), `Ok(value)` is the body result.
#[derive(Debug)]
pub enum RailOutcome<T> {
    /// The body ran and produced a value.
    Ok(T),
    /// Force-finish was requested before the body — skipped (no value).
    Skipped,
}

/// Error from a railed body. Rust port of Java's `Exception` propagation:
/// the body returns `Result<T, RailError>`; `RailExecutor` propagates the
/// error when no retry is requested (Java rethrows `RuntimeException` as-is
/// and wraps checked exceptions).
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct RailError(String);

impl RailError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    pub fn message(&self) -> String {
        self.0.clone()
    }
}

/// Utility that replaces Python's `@rail` decorator. Rust port of Java
/// `RailExecutor`.
///
/// Fires before/after/on_exception events around a body, with optional retry
/// via [`super::rail_directives::RetryRequest`] (set by an `on_*_exception` rail through
/// `ctx.request_retry`). The retry loop:
/// 1. Clear any prior retry request; reset attempt + exception.
/// 2. Fire `before` (if set).
/// 3. If a force-finish is pending → return `Skipped`.
/// 4. Run the body.
/// 5. On exception: set the exception, fire `on_exception`, consume any
///    retry request — if none, propagate (`Err`); if one, sleep
///    `delay_seconds` (if >0), increment attempt, loop. (Java rethrows
///    `RuntimeException` as-is and wraps checked exceptions; Rust errors
///    flow back as `Err`.)
/// 6. `after` always fires in the finally block (after-rail failures are
///    swallowed — a rail must never break the loop).
///
/// Sync vs async: Java's `RailExecutor.execute` is synchronous and sleeps
/// on the (virtual) thread. The Rust port is async because rails are async
/// and the body (model/tool calls) is async; the agent loop already drives
/// this on a tokio worker. Java's `Thread.sleep` retry delay becomes
/// `tokio::time::sleep`.
pub struct RailExecutor;

impl RailExecutor {
    /// Execute a body with rail lifecycle events.
    ///
    /// - `ctx`: the mutable callback context (rails mutate its retry/force-
    ///   finish/exception state).
    /// - `before`/`after`/`on_exception`: optional events; `None` skips.
    /// - `firer`: the agent's firer (delegates `fire` to the agent's callback
    ///   manager); `None` fires only the local rails (used in tests).
    /// - `body_factory`: a closure the executor calls to START each attempt —
    ///   returns a fresh `Future` producing `Result<T, RailError>`. A fresh
    ///   future per attempt is required because Rust futures are one-shot
    ///   (they cannot be re-polled after completion); Java's `Supplier<T>` is
    ///   re-callable, so `body_factory` is the direct analogue.
    pub async fn execute<'a, T, Fut>(
        ctx: &mut AgentCallbackContext<'a>,
        before: Option<AgentCallbackEvent>,
        after: Option<AgentCallbackEvent>,
        on_exception: Option<AgentCallbackEvent>,
        firer: Option<&'a dyn AgentCallbackFirer>,
        body_factory: impl Fn(&AgentCallbackContext<'a>) -> Fut,
    ) -> Result<RailOutcome<T>, RailError>
    where
        Fut: std::future::Future<Output = Result<T, RailError>>,
    {
        let mut attempt: u32 = 0;
        loop {
            // Reset per-attempt state.
            let _ = ctx.consume_retry_request();
            ctx.retry_attempt = attempt;
            ctx.exception = None;

            // try-block equivalent: before + force-check + body.
            if let Some(ev) = before {
                ctx.fire(ev, firer).await;
            }
            if ctx.has_force_finish_request() {
                // finally: after
                fire_after_safely(ctx, after, firer).await;
                return Ok(RailOutcome::Skipped);
            }
            // Java `railedExecuteSingleToolCall` reads `ctx.getExtra().get("_skip_tool")`
            // inside the railed body. A before rail (e.g. MCP Path C
            // `submit_mcp_input_resp`) sets it so the body is replaced by a
            // synthetic tool result carried on `ctx.inputs` (returned via the
            // caller's `Skipped` handling).
            if ctx
                .extra
                .get("_skip_tool")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                fire_after_safely(ctx, after, firer).await;
                return Ok(RailOutcome::Skipped);
            }

            match body_factory(&*ctx).await {
                Ok(value) => {
                    // finally: after
                    fire_after_safely(ctx, after, firer).await;
                    return Ok(RailOutcome::Ok(value));
                }
                Err(err) => {
                    ctx.exception = Some(err.message());
                    if let Some(ev) = on_exception {
                        ctx.fire(ev, firer).await;
                    }
                    let retry = ctx.consume_retry_request();
                    match retry {
                        None => {
                            // finally: after, then propagate.
                            fire_after_safely(ctx, after, firer).await;
                            return Err(err);
                        }
                        Some(req) => {
                            if req.delay_seconds > 0.0 {
                                tokio::time::sleep(std::time::Duration::from_secs_f64(
                                    req.delay_seconds,
                                ))
                                .await;
                            }
                            attempt += 1;
                            // finally-per-attempt: after fires at the end of
                            // THIS attempt (matching Java's finally block
                            // running on every iteration, success or retry).
                            fire_after_safely(ctx, after, firer).await;
                            continue;
                        }
                    }
                }
            }
        }
    }
}

/// Fire the `after` event, swallowing any failure (mirrors Java's
/// `try { ctx.fire(after) } catch (Exception e) { Loggers.AGENT.warning(...) }`).
/// The firer itself swallows rail failures (a rail must not break the loop).
async fn fire_after_safely(
    ctx: &mut AgentCallbackContext<'_>,
    event: Option<AgentCallbackEvent>,
    firer: Option<&'_ dyn AgentCallbackFirer>,
) {
    if let Some(ev) = event {
        ctx.fire(ev, firer).await;
    }
}
