//! Python lite-memory frontmatter (a line codec, deliberately not YAML).
use super::{invalid, Result};
use std::collections::BTreeMap;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PythonMemory {
    pub name: String,
    pub description: String,
    pub category: String,
    pub body: String,
}
impl PythonMemory {
    pub fn parse(markdown: &str) -> Result<Self> {
        let normalized = markdown.replace("\r\n", "\n");
        let source = normalized.trim();
        let rest = source
            .strip_prefix("---\n")
            .ok_or_else(|| invalid("missing memory frontmatter"))?;
        let (header, body) = rest
            .split_once("\n---")
            .ok_or_else(|| invalid("missing memory delimiter"))?;
        if !body.is_empty() && !body.starts_with('\n') {
            return Err(invalid("invalid memory delimiter"));
        }
        let mut fields = BTreeMap::new();
        for line in header.lines() {
            if let Some((key, value)) = line.split_once(':') {
                fields.insert(key.trim(), value.trim());
            }
        }
        let field = |key| {
            fields
                .get(key)
                .filter(|v| !v.is_empty())
                .map(|v| v.to_string())
                .ok_or_else(|| invalid("memory requires name, description and type"))
        };
        let category = field("type")?;
        if !["user", "feedback", "project", "reference"].contains(&category.as_str()) {
            return Err(invalid("invalid Python memory type"));
        }
        let body = body.trim().to_string();
        if body.is_empty() {
            return Err(invalid("memory body is empty"));
        }
        Ok(Self {
            name: field("name")?,
            description: field("description")?,
            category,
            body,
        })
    }
    pub fn markdown(&self) -> Result<String> {
        if [&self.name, &self.description, &self.category]
            .iter()
            .any(|s| s.contains(['\r', '\n']) || s.trim().is_empty())
        {
            return Err(invalid("invalid memory metadata"));
        }
        let result = format!(
            "---\nname: {}\ndescription: {}\ntype: {}\n---\n\n{}",
            self.name, self.description, self.category, self.body
        );
        Self::parse(&result)?;
        Ok(result)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn python_roundtrip_preserves_colons_unicode_and_crlf() {
        let text = "---\r\nname: 用户: 喜好\r\ndescription: Language: Rust\r\ntype: user\r\n---\r\n\r\nPrefer Rust.";
        let memory = PythonMemory::parse(text).unwrap();
        assert_eq!(memory.name, "用户: 喜好");
        assert_eq!(
            PythonMemory::parse(&memory.markdown().unwrap()).unwrap(),
            memory
        );
    }
    #[test]
    fn rejects_missing_fields_invalid_type_and_empty_body() {
        for text in [
            "---\nname: test\ntype: user\n---\nbody",
            "---\nname: test\ndescription: test\ntype: team\n---\nbody",
            "---\nname: test\ndescription: test\ntype: user\n---",
        ] {
            assert!(PythonMemory::parse(text).is_err());
        }
    }
}
