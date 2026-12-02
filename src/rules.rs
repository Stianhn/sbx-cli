//! Reads `sbx policy ls --json --source local` output and converts the user's
//! rules back into `sbx policy allow|deny network ...` argument lists.
//!
//! Parsing is strict: an unexpected shape is an error or an unsupported rule, so
//! the caller aborts *before* destroying any state instead of dropping rules.

use serde_json::Value;

#[derive(Debug, Clone)]
pub struct Rule(Value);

/// Every rule except the ones the preset creates itself.
pub fn extract_rules(doc: &Value) -> Result<Vec<Rule>, String> {
    let rules = doc
        .get("rules")
        .and_then(Value::as_array)
        .ok_or("expected a `rules` array in sbx output")?;
    Ok(rules
        .iter()
        .filter(|r| {
            let is_default = r["provenance"]["created_via"] == "default";
            let is_fallback = r["id"] == "default-deny-all";
            !(is_default || is_fallback)
        })
        .map(|r| Rule(r.clone()))
        .collect())
}

fn strings(v: &Value) -> Vec<&str> {
    v.as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

impl Rule {
    /// Arguments (after `sbx`) that recreate this rule, or why that is impossible.
    pub fn to_args(&self) -> Result<Vec<String>, String> {
        let r = &self.0;
        let fail = |why: &str| Err(format!("{why}: {r}"));

        match r["provenance"]["created_via"].as_str() {
            Some("added" | "approval") => {}
            _ => return fail("unknown rule origin"),
        }
        if r["resource_type"] != "network" {
            return fail("only network rules can be restored");
        }
        let decision = match r["decision"].as_str() {
            Some(d @ ("allow" | "deny")) => d,
            _ => return fail("unknown decision"),
        };
        let mut protocols = vec![];
        for action in strings(&r["actions"]) {
            match action.strip_prefix("net:connect:") {
                Some(p @ ("tcp" | "udp")) => protocols.push(p),
                _ => return fail("unsupported action"),
            }
        }
        let resources = strings(&r["resources"]);
        if protocols.is_empty() || resources.is_empty() {
            return fail("missing actions or resources");
        }

        let mut args: Vec<String> = vec!["policy".into(), decision.into(), "network".into()];
        match r["applies_to"].as_str() {
            Some("all") => {}
            Some(target) => match target.strip_prefix("sandbox:") {
                Some(name) => args.extend(["--sandbox".into(), name.into()]),
                None => return fail("unknown scope"),
            },
            None => return fail("missing scope"),
        }
        args.extend(["--protocol".into(), protocols.join(",")]);
        args.push(resources.join(","));
        Ok(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rule(created_via: &str, applies_to: &str, kind: &str, actions: &[&str]) -> Value {
        json!({"id": "x", "decision": "allow", "resource_type": kind, "applies_to": applies_to,
               "resources": ["a.com"], "actions": actions,
               "provenance": {"created_via": created_via}})
    }

    fn only(r: Value) -> Result<Vec<String>, String> {
        extract_rules(&json!({"rules": [r]})).unwrap()[0].to_args()
    }

    #[test]
    fn preset_defaults_are_skipped() {
        // Trimmed from real `sbx` output.
        let doc = json!({"rules": [
            {"id": "default-allow-all", "provenance": {"created_via": "default"}},
            {"id": "default-deny-all"}
        ]});
        assert!(extract_rules(&doc).unwrap().is_empty());
    }

    #[test]
    fn restores_scope_and_protocols() {
        let r = rule("approval", "sandbox:dev", "network", &["net:connect:tcp", "net:connect:udp"]);
        assert_eq!(
            only(r).unwrap(),
            ["policy", "allow", "network", "--sandbox", "dev", "--protocol", "tcp,udp", "a.com"]
        );
    }

    #[test]
    fn rejects_what_it_does_not_understand() {
        assert!(only(rule("added", "all", "filesystem:read", &["fs:mount:read"])).is_err());
        assert!(only(rule("added", "all", "network", &["net:http:get"])).is_err());
        assert!(only(rule("added", "team:x", "network", &["net:connect:tcp"])).is_err());
        assert!(extract_rules(&json!([])).is_err());
    }
}
