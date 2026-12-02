//! Pending approvals, as reported by `sbx policy approval ls --json`.

use anyhow::{Context, Result};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct Approval {
    pub id: String,
    pub sandbox: String,
    pub title: String,
    pub detail: String,
    pub created_at: String,
    pub options: Vec<Choice>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub id: String,
    pub label: String,
}

/// Text partly comes from inside a sandbox, so strip terminal control characters.
fn text(v: &Value) -> String {
    v.as_str()
        .unwrap_or_default()
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect()
}

/// An ID passed back to `sbx`; it must not be empty or look like a flag.
fn id(v: &Value) -> Result<String> {
    v.as_str()
        .filter(|s| !s.is_empty() && !s.starts_with('-'))
        .map(String::from)
        .with_context(|| format!("invalid id in sbx output: {v}"))
}

pub fn parse(raw: &str) -> Result<Vec<Approval>> {
    let doc: Value = serde_json::from_str(raw).context("could not parse approval list")?;
    // Assumption: an empty list may be printed as `null`.
    if doc.is_null() {
        return Ok(vec![]);
    }
    doc.as_array()
        .context("expected a list of approvals")?
        .iter()
        .map(|a| {
            let options = a["options"]
                .as_array()
                .context("approval without options")?
                .iter()
                .map(|o| Ok(Choice { id: id(&o["id"])?, label: text(&o["label"]) }))
                .collect::<Result<_>>()?;
            Ok(Approval {
                id: id(&a["id"])?,
                sandbox: text(&a["sandbox_name"]),
                title: text(&a["title"]),
                detail: text(&a["detail"]),
                created_at: text(&a["created_at"]),
                options,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // One entry from real `sbx` output.
    const REAL: &str = r#"[{"created_at":"2026-12-02T19:23:00.432182357+01:00",
      "detail":"Protocol: TCP\nResource type: domain\nno matching allow rule (default deny)",
      "id":"network:n64seMM6zD_PYPTiXYDXrxe2-ABw_TNJldcl68LoV1s",
      "options":[{"id":"allow","label":"Allow"},{"id":"dismiss","label":"Dismiss"}],
      "sandbox_name":"claude-sbx-cli","title":"example.com:443"}]"#;

    #[test]
    fn parses_real_output() {
        let a = &parse(REAL).unwrap()[0];
        assert_eq!(a.title, "example.com:443");
        assert_eq!(a.sandbox, "claude-sbx-cli");
        assert_eq!(a.options[1].id, "dismiss");
    }

    #[test]
    fn rejects_flag_like_ids_and_strips_escapes() {
        assert!(parse(r#"[{"id":"--cloud","options":[]}]"#).is_err());
        let a = parse(r#"[{"id":"a","title":"x\u001b[2Jy","options":[]}]"#).unwrap();
        assert_eq!(a[0].title, "x[2Jy");
    }
}
