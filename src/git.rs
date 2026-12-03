//! Share the host's git name and email with sandboxes and, only if asked,
//! GitHub access. The token stays on the host: `sbx` reads it from `gh` itself
//! and its proxy adds it to requests.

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

/// Arguments for `sbx`; `None` stores the secret globally.
fn secret_args(sandbox: Option<&str>) -> Vec<&str> {
    // --force: sbx cannot prompt behind the menu; the menu confirms instead.
    let mut args = vec!["secret", "set", "github", "--command", "gh auth token", "--force"];
    if let Some(name) = sandbox {
        args.extend(["--sandbox", name]);
    }
    args
}

pub fn share_token(sandbox: Option<&str>) -> String {
    let scope = sandbox.unwrap_or("global");
    let result = sbx(&secret_args(sandbox)).and_then(|out| {
        if !out.status.success() {
            bail!("{}", String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(())
    });
    match result {
        Ok(()) => format!("ok      GitHub token ({scope})"),
        Err(e) => format!("FAILED  GitHub token ({scope}): {e:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_never_an_argument_value() {
        assert_eq!(
            secret_args(Some("dev")),
            ["secret", "set", "github", "--command", "gh auth token", "--force", "--sandbox", "dev"]
        );
        assert!(!secret_args(None).contains(&"--sandbox"));
    }

    #[test]
    fn parses_quiet_listing() {
        assert_eq!(parse_names("a\n\n b \n--cloud\n"), ["a", "b"]);
    }
}
