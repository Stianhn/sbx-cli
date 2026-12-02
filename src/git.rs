//! Copy the host's git name and email into sandboxes. Nothing else is shared:
//! no credentials, aliases or other git configuration.

use crate::sbx;
use anyhow::{bail, Context, Result};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct Identity {
    pub name: String,
    pub email: String,
}

fn host_value(key: &str) -> Result<String> {
    let out = Command::new("git")
        .args(["config", "--global", "--get", key])
        .output()
        .context("could not run `git` on this machine")?;
    let value = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || value.is_empty() {
        bail!("`{key}` is not set. Run: git config --global {key} \"...\"");
    }
    Ok(value)
}

pub fn host_identity() -> Result<Identity> {
    Ok(Identity {
        name: host_value("user.name")?,
        email: host_value("user.email")?,
    })
}

fn parse_names(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|n| !n.is_empty() && !n.starts_with('-'))
        .map(String::from)
        .collect()
}

pub fn sandboxes() -> Result<Vec<String>> {
    let out = sbx(&["ls", "-q"])?;
    if !out.status.success() {
        bail!("`sbx ls` failed: {}", String::from_utf8_lossy(&out.stderr));
    }
    Ok(parse_names(&String::from_utf8_lossy(&out.stdout)))
}

fn set_in(sandbox: &str, identity: &Identity) -> Result<()> {
    for (key, value) in [("user.name", &identity.name), ("user.email", &identity.email)] {
        let out = sbx(&["exec", sandbox, "git", "config", "--global", key, value])?;
        if !out.status.success() {
            bail!("{}", String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
    }
    Ok(())
}

/// Apply to every target, continuing past failures, and report each result.
pub fn share(targets: &[String], identity: &Identity) -> String {
    targets
        .iter()
        .map(|t| match set_in(t, identity) {
            Ok(()) => format!("ok      {t}"),
            Err(e) => format!("FAILED  {t}: {e:#}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_quiet_listing() {
        assert_eq!(parse_names("a\n\n b \n--cloud\n"), ["a", "b"]);
    }
}
