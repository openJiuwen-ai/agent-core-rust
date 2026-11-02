# openjiuwen_core::models::PromptTemplate

Replaces `{key}` placeholders using key/value pairs from a JSON object.

Source: `crates/core/src/models/prompt_template.rs`.

## struct PromptTemplate

### new / format / content

```rust
pub fn new(content: &str) -> Self;
pub fn format(&self, values: &serde_json::Value) -> Self;
pub fn content(&self) -> &str;
```

**Parameters**: `content` is the template text. For a JSON object, `values` replaces matching placeholders; strings are inserted directly and other values use JSON text.

**Returns**: `format` returns a new template and preserves the original. `content` borrows its text.

**Defaults**: Missing variables remain as placeholders. A non-object `values` leaves the text unchanged. Missing variables do not produce an error on this formatting path.

**Example (snippet)**:

```rust
use openjiuwen_core::models::PromptTemplate;

fn render() -> String {
    let template = PromptTemplate::new("Hello {name}, count={count}");
    let rendered = template.format(&serde_json::json!({"name": "Alice", "count": 3}));
    rendered.content().to_owned()
}
```

[Back to prompt overview](../prompt.README.md)
