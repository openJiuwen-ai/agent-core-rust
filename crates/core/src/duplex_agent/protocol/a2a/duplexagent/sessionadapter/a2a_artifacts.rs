//! 基于服务端事件标识按序组装委派产物，避免重放相同分片和发布未完整内容。
use super::*;
use indexmap::IndexMap;

#[derive(Default)]
pub(super) struct A2aArtifacts {
    values: IndexMap<String, Value>,
    seen: HashMap<String, HashSet<String>>,
    unfinished: HashSet<String>,
}
fn identifier(item: &Value) -> RpcResult<String> {
    item.get("artifactId")
        .or_else(|| item.get("artifact_id"))
        .and_then(Value::as_str)
        .filter(|id| !id.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| RpcFailure::response("missing A2A artifact id"))
}
fn event_id(frame: &Value) -> Option<String> {
    ["eventId", "event_id", "sequence"]
        .iter()
        .find_map(|k| match frame.get(*k)? {
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
}
impl A2aArtifacts {
    pub(super) fn apply(&mut self, task: &Value) -> RpcResult<()> {
        if let Some(artifact) = task.get("artifact").filter(|v| v.is_object()) {
            self.update(task, artifact)?;
        }
        if let Some(all) = task["artifacts"].as_array() {
            for item in all {
                let id = identifier(item)?;
                self.unfinished.remove(&id);
                self.values.insert(id, item.clone());
            }
        }
        Ok(())
    }

    fn update(&mut self, frame: &Value, artifact: &Value) -> RpcResult<()> {
        let id = identifier(artifact)?;
        if let Some(event) = event_id(frame) {
            if !self.seen.entry(id.clone()).or_default().insert(event) {
                return Ok(());
            }
        }
        let append = frame["append"] == true;
        if frame["lastChunk"] == true || frame["last_chunk"] == true {
            self.unfinished.remove(&id);
        } else if frame.get("lastChunk").is_some() || frame.get("last_chunk").is_some() {
            self.unfinished.insert(id.clone());
        } else if !append {
            self.unfinished.remove(&id);
        }
        if !append {
            self.values.insert(id, artifact.clone());
            return Ok(());
        }
        let previous = self
            .values
            .get_mut(&id)
            .ok_or_else(|| RpcFailure::response("missing initial A2A chunk"))?;
        if previous.get("parts").is_none() {
            previous["parts"] = json!([]);
        }
        let parts = previous["parts"]
            .as_array_mut()
            .ok_or_else(|| RpcFailure::response("invalid A2A parts"))?;
        if let Some(extra) = artifact["parts"].as_array() {
            parts.extend(extra.iter().cloned());
        }
        if let Some(extra) = artifact["metadata"].as_object() {
            if previous.get("metadata").is_none() {
                previous["metadata"] = json!({});
            }
            let all = previous["metadata"]
                .as_object_mut()
                .ok_or_else(|| RpcFailure::response("invalid artifact metadata"))?;
            all.extend(extra.clone());
        }
        Ok(())
    }

    pub(super) fn select(&self, progress: bool) -> Vec<Value> {
        self.values
            .iter()
            .filter(|(id, item)| {
                !self.unfinished.contains(*id)
                    && text(&item["metadata"], "stage").eq_ignore_ascii_case("working") == progress
            })
            .map(|(_, item)| item.clone())
            .collect()
    }
    pub(super) fn attach(result: &mut Value, items: Vec<Value>) {
        if items.is_empty() {
            return;
        }
        if !result["metadata"].is_object() {
            result["metadata"] = json!({});
        }
        for item in &items {
            for key in ["business_status", "result_text", "suppress_text_display"] {
                if let Some(field) = item["metadata"].get(key) {
                    if result["metadata"].get(key).is_none() {
                        result["metadata"][key] = field.clone();
                    }
                }
            }
        }
        result["artifacts"] = Value::Array(items);
    }
}
