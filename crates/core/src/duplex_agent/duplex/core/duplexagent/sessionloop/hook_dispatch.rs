//! 装配时一次性解析可选的阶段适配器，旧钩子和新钩子互斥。
use super::{super::session_api::*, tool_dispatch::ToolDispatch};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

pub(super) struct BoundPorts {
    pub(super) raw: Bindings,
    pub(super) hooks: Arc<HookDispatch>,
    pub(super) executors: HashMap<String, Arc<ToolDispatch>>,
    pub(super) adapters: Vec<Arc<ToolDispatch>>,
}
impl BoundPorts {
    pub(super) fn bind(raw: Bindings) -> PortResult<Self> {
        let hooks = Arc::new(HookDispatch::new(raw.hooks.clone())?);
        let mut adapters: Vec<Arc<ToolDispatch>> = vec![];
        let mut executors = HashMap::new();
        for (name, port) in &raw.executors {
            let adapter = adapters
                .iter()
                .find(|a| Arc::ptr_eq(&a.legacy, port))
                .cloned();
            let adapter = adapter.unwrap_or_else(|| {
                let bound = Arc::new(ToolDispatch::new(port.clone(), hooks.clone()));
                adapters.push(bound.clone());
                bound
            });
            executors.insert(name.clone(), adapter);
        }
        Ok(Self {
            raw,
            hooks,
            executors,
            adapters,
        })
    }
}

pub(super) struct HookDispatch {
    legacy: Arc<dyn Hooks>,
    stages: Option<Arc<dyn StageHooks>>,
    keys: HashSet<String>,
}

pub(super) fn notification() -> Live {
    Live(Arc::new(|| true))
}

impl HookDispatch {
    fn new(legacy: Arc<dyn Hooks>) -> PortResult<Self> {
        let stages = legacy.stage_hooks();
        let keys = if stages.is_some() {
            legacy.metadata_keys()
        } else {
            HashSet::new()
        };
        if keys.iter().any(|key| !Input::editable_attribute(key)) {
            return Err(PortError::invalid("reserved metadata key"));
        }
        Ok(Self {
            legacy,
            stages,
            keys,
        })
    }

    pub(super) fn metadata(&self, attributes: &Attributes) -> Attributes {
        attributes
            .iter()
            .filter(|(k, _)| k.starts_with("rail.request.") || self.keys.contains(*k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    pub(super) fn context<P>(
        &self,
        scope: &Scope,
        generation: u64,
        attrs: &Attributes,
        live: Live,
        payload: P,
    ) -> HookContext<P> {
        HookContext {
            scope: scope.clone(),
            generation,
            metadata: self.metadata(attrs),
            live,
            payload,
        }
    }

    fn round<P>(&self, view: &View, live: Live, payload: P) -> HookContext<P> {
        self.context(
            &view.scope,
            view.generation,
            &view.environment,
            live,
            payload,
        )
    }

    pub(super) async fn before_invoke(
        &self,
        scope: &Scope,
        generation: u64,
        input: Input,
        live: Live,
    ) -> PortResult<Input> {
        let Some(stage) = &self.stages else {
            return self.legacy.before_invoke(scope, generation, input).await;
        };
        let ctx = self.context(scope, generation, &input.attributes, live, input.clone());
        stage.before_invoke(ctx).await
    }

    pub(super) async fn after_invoke(
        &self,
        scope: &Scope,
        generation: u64,
        input: Input,
        terminal: Receipt,
    ) {
        let Some(stage) = &self.stages else {
            return self
                .legacy
                .after_invoke(scope, generation, input, terminal)
                .await;
        };
        stage
            .after_invoke(self.context(
                scope,
                generation,
                &input.attributes,
                notification(),
                InvokeEnd {
                    input: input.clone(),
                    terminal,
                },
            ))
            .await
    }

    pub(super) async fn before_round(
        &self,
        view: View,
        budget: Duration,
        live: Live,
    ) -> PortResult<View> {
        let Some(stage) = &self.stages else {
            return self.legacy.before_round(view, budget, live).await;
        };
        stage
            .before_round(self.round(
                &view,
                live,
                RoundStart {
                    view: view.clone(),
                    budget,
                },
            ))
            .await
    }

    pub(super) async fn before_model_call(
        &self,
        input: RoundInput,
        live: Live,
    ) -> PortResult<RoundInput> {
        let Some(stage) = &self.stages else {
            return self.legacy.before_model_call(input, live).await;
        };
        let view = input.view.clone();
        stage
            .before_model_call(self.round(&view, live, input))
            .await
    }

    pub(super) async fn after_model_call(
        &self,
        input: RoundInput,
        answer: Answer,
        prefix: String,
        live: Live,
    ) -> PortResult<Answer> {
        let Some(stage) = &self.stages else {
            return self
                .legacy
                .after_model_call(input, answer, prefix, live)
                .await;
        };
        let view = input.view.clone();
        stage
            .after_model_call(self.round(
                &view,
                live,
                ModelEnd {
                    input,
                    answer,
                    prefix,
                },
            ))
            .await
    }

    pub(super) async fn after_round(
        &self,
        input: RoundInput,
        answer: Answer,
        completion: Completion,
        live: Live,
    ) -> PortResult<Answer> {
        let Some(stage) = &self.stages else {
            return self
                .legacy
                .after_round(input, answer, completion, live)
                .await;
        };
        let view = input.view.clone();
        stage
            .after_round(self.round(
                &view,
                live,
                RoundEnd {
                    input,
                    answer,
                    completion,
                },
            ))
            .await
    }

    pub(super) async fn on_model_exception(&self, input: RoundInput, attempt: u32, reason: String) {
        let Some(stage) = &self.stages else {
            return self.legacy.on_model_exception(input, attempt, reason).await;
        };
        let view = input.view.clone();
        stage
            .on_model_exception(self.round(
                &view,
                notification(),
                ModelFaultInfo {
                    input,
                    attempt,
                    reason,
                },
            ))
            .await
    }

    pub(super) async fn failure(
        &self,
        view: View,
        input: Vec<Message>,
        reason: String,
        live: Live,
    ) -> PortResult<Answer> {
        let Some(stage) = &self.stages else {
            return self.legacy.failure(view, input, reason).await;
        };
        stage
            .failure(self.round(
                &view,
                live,
                FallbackInfo {
                    view: view.clone(),
                    input,
                    reason,
                },
            ))
            .await
    }
}
