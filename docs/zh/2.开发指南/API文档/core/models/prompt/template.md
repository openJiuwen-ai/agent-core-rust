# openjiuwen_core::models::PromptTemplate

使用 JSON 对象的键值替换 `{key}` 占位符。

源码：`crates/core/src/models/prompt_template.rs`。

## struct PromptTemplate

### new / format / content

```rust
pub fn new(content: &str) -> Self;
pub fn format(&self, values: &serde_json::Value) -> Self;
pub fn content(&self) -> &str;
```

**参数**：`content` 是模板文本。`values` 为 JSON 对象时逐键替换；字符串直接插入，其他值使用 JSON 文本。

**返回**：`format` 返回新的模板，保留原模板；`content` 借用当前文本。

**默认行为**：缺失变量保留原占位符；`values` 不是对象时保持文本不变。此格式化路径不因变量缺失返回错误。

**样例（片段）**：

```rust
use openjiuwen_core::models::PromptTemplate;

fn render() -> String {
    let template = PromptTemplate::new("Hello {name}, count={count}");
    let rendered = template.format(&serde_json::json!({"name": "Alice", "count": 3}));
    rendered.content().to_owned()
}
```

[返回 prompt 总览](../prompt.README.md)
