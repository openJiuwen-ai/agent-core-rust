//! Shared asynchronous ReAct iteration driver within openjiuwen-core.
//!
//! An adapter owns one model / tool iteration and its state. The driver owns
//! progression, the iteration budget, early completion, and error propagation.
//! Model providers, rails, sessions, streaming, and Duplex scheduling are
//! adapter concerns. There are no runtime dependencies on an agent framework.

use std::future::Future;

/// State is returned on both completion and budget exhaustion so an adapter
/// can persist its transcript, flush pending tools, and run lifecycle hooks.
#[derive(Debug)]
pub struct LoopOutcome<S, T> {
    pub state: S,
    pub output: Option<T>,
    pub iterations: usize,
}

/// Stateless driver shared by Single and Duplex ReAct adapters.
pub struct ReActLoop;

impl ReActLoop {
    /// Execute one adapter step for each iteration in the supplied budget.
    ///
    /// Return `Some(output)` to finish, `None` to continue, or `Err` to stop
    /// immediately. Passing state by value allows an async step to borrow an
    /// agent/session across await points without cloning them or using locks.
    /// A resumed Duplex round supplies `start..limit`; a new Single round uses
    /// `0..limit`. Dropping the returned future cancels the active step.
    pub async fn run<I, S, T, E, F, Fut>(
        iterations: I,
        mut state: S,
        mut step: F,
    ) -> Result<LoopOutcome<S, T>, E>
    where
        I: IntoIterator,
        F: FnMut(S, I::Item) -> Fut,
        Fut: Future<Output = Result<(S, Option<T>), E>>,
    {
        let mut completed = 0;
        for iteration in iterations {
            let (next, output) = step(state, iteration).await?;
            state = next;
            completed += 1;
            if output.is_some() {
                return Ok(LoopOutcome {
                    state,
                    output,
                    iterations: completed,
                });
            }
        }
        Ok(LoopOutcome {
            state,
            output: None,
            iterations: completed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[tokio::test]
    async fn tool_round_then_answer_preserves_state_and_stops() {
        let outcome = ReActLoop::run(0..5, Vec::new(), |mut messages, round| async move {
            messages.push(if round == 0 { "tool_result" } else { "answer" });
            Ok::<_, ()>((messages, (round == 1).then_some("done")))
        })
        .await
        .unwrap();
        assert_eq!(outcome.state, ["tool_result", "answer"]);
        assert_eq!(outcome.output, Some("done"));
        assert_eq!(outcome.iterations, 2);
    }

    #[tokio::test]
    async fn resumed_round_exhausts_budget_without_resetting_index() {
        let outcome = ReActLoop::run(3..5, Vec::new(), |mut seen, round| async move {
            seen.push(round);
            Ok::<_, ()>((seen, None::<()>))
        })
        .await
        .unwrap();
        assert_eq!(outcome.state, [3, 4]);
        assert!(outcome.output.is_none());
        assert_eq!(outcome.iterations, 2);
        let empty = ReActLoop::run(0..0, 42, |_, _| async {
            Err::<(i32, Option<()>), _>("no budget: step must not run")
        })
        .await
        .unwrap();
        assert_eq!(empty.state, 42);
        assert_eq!(empty.iterations, 0);
    }

    #[tokio::test]
    async fn error_stops_before_the_next_model_call() {
        let calls = AtomicUsize::new(0);
        let result = ReActLoop::run(0..10, (), |_, _| async {
            calls.fetch_add(1, Ordering::SeqCst);
            Err::<((), Option<()>), _>("model failed")
        })
        .await;
        assert_eq!(result.unwrap_err(), "model failed");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn cancelling_a_step_drops_adapter_state() {
        #[derive(Debug)]
        struct Guard(Arc<AtomicUsize>);
        impl Drop for Guard {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let dropped = Arc::new(AtomicUsize::new(0));
        let (started, ready) = tokio::sync::oneshot::channel();
        let state = (Guard(dropped.clone()), Some(started));
        let task = tokio::spawn(ReActLoop::run(
            0..5,
            state,
            |(guard, mut started), _| async move {
                started.take().unwrap().send(()).unwrap();
                std::future::pending::<()>().await;
                Ok::<_, ()>(((guard, started), None::<()>))
            },
        ));
        ready.await.unwrap();
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert_eq!(dropped.load(Ordering::SeqCst), 1);
    }
}
