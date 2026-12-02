mod approvals;
mod git;
mod rules;
mod tui;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use rules::{extract_rules, Rule};
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Parser)]
#[command(name = "sbx-cli", version, about = "Manage settings for Docker Sandboxes (sbx)")]
struct Cli {
    /// Omit to open the interactive menu
    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Manage the global network policy
    Policy {
        #[command(subcommand)]
        command: PolicyCmd,
    },
}

#[derive(Subcommand)]
enum PolicyCmd {
    /// Change the global policy level, preserving your custom rules
    Set {
        level: Level,
        /// Show what would happen without changing anything
        #[arg(long)]
        dry_run: bool,
        /// Skip the confirmation prompt
        #[arg(short, long)]
        yes: bool,
    },
    /// Show current policies (passes through to `sbx policy ls`)
    Show,
}

#[derive(Clone, Copy, ValueEnum)]
enum Level {
    All,
    Balanced,
    None,
}

impl Level {
    fn preset(self) -> &'static str {
        match self {
            Level::All => "allow-all",
            Level::Balanced => "balanced",
            Level::None => "deny-all",
        }
    }
}

fn sbx(args: &[&str]) -> Result<std::process::Output> {
    Command::new("sbx").args(args).stdin(Stdio::null()).output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            anyhow::anyhow!("`sbx` was not found on PATH; install Docker Sandboxes first")
        } else {
            e.into()
        }
    })
}

fn sbx_checked(args: &[String]) -> Result<()> {
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let out = sbx(&refs)?;
    if !out.status.success() {
        bail!(
            "`sbx {}` failed:\n{}{}",
            args.join(" "),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(())
}

/// Capture the user's own rules. Returns the raw JSON (for backup) and rules.
fn capture() -> Result<(String, Vec<Rule>)> {
    let out = sbx(&[
        "policy", "ls", "--wide", "--json", "--source", "local",
    ])?;
    if !out.status.success() {
        bail!("`sbx policy ls` failed: {}", String::from_utf8_lossy(&out.stderr));
    }
    let raw = String::from_utf8(out.stdout).context("sbx output was not UTF-8")?;
    let doc = serde_json::from_str(&raw).context("could not parse `sbx policy ls --json` output")?;
    let rules = extract_rules(&doc).map_err(anyhow::Error::msg)?;
    Ok((raw, rules))
}

fn backup(raw: &str) -> Result<std::path::PathBuf> {
    let dir = dirs::config_dir().context("no config dir")?.join("sbx-cli").join("backups");
    std::fs::create_dir_all(&dir)?;
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let path = dir.join(format!("rules-{ts}.json"));
    std::fs::write(&path, raw)?;
    Ok(path)
}

fn confirm(msg: &str) -> Result<bool> {
    print!("{msg} [y/N] ");
    std::io::stdout().flush()?;
    let mut s = String::new();
    std::io::stdin().read_line(&mut s)?;
    Ok(matches!(s.trim().to_lowercase().as_str(), "y" | "yes"))
}

fn list_approvals() -> Result<Vec<approvals::Approval>> {
    let out = sbx(&["policy", "approval", "ls", "--json"])?;
    if !out.status.success() {
        bail!("`sbx policy approval ls` failed: {}", String::from_utf8_lossy(&out.stderr));
    }
    approvals::parse(&String::from_utf8(out.stdout).context("sbx output was not UTF-8")?)
}

fn respond(approval: &str, option: &str) -> Result<()> {
    sbx_checked(&["policy", "approval", "respond", approval, "--option", option].map(String::from))
}

struct Plan {
    raw: String,
    restore: Vec<Vec<String>>,
}

/// Work out what has to be restored. Fails, changing nothing, if any rule can't be.
fn plan() -> Result<Plan> {
    let (raw, rules) = capture()?;
    let mut restore = vec![];
    let mut unsupported = vec![];
    for r in &rules {
        match r.to_args() {
            Ok(a) => restore.push(a),
            Err(e) => unsupported.push(e),
        }
    }
    if !unsupported.is_empty() {
        bail!("cannot restore these rules, so nothing was changed:\n{}", unsupported.join("\n"));
    }
    Ok(Plan { raw, restore })
}

/// Back up, reset, initialise the preset and restore the rules.
fn apply(level: Level, plan: &Plan) -> Result<String> {
    let path = backup(&plan.raw)?;
    let saved = format!("Original rules are saved in {}", path.display());

    sbx_checked(&["policy".into(), "reset".into(), "--force".into()]).context(saved.clone())?;
    sbx_checked(&["policy".into(), "init".into(), level.preset().into()]).context(saved.clone())?;

    let failed: Vec<String> = plan
        .restore
        .iter()
        .filter_map(|a| sbx_checked(a).err().map(|e| format!("{e:#}")))
        .collect();
    if !failed.is_empty() {
        bail!(
            "level set to `{}`, but {} rule(s) were not restored:\n{}\n{saved}",
            level.preset(),
            failed.len(),
            failed.join("\n")
        );
    }
    Ok(format!(
        "Level is now `{}`; restored {} rule(s).\n{saved}",
        level.preset(),
        plan.restore.len()
    ))
}

fn set(level: Level, dry_run: bool, yes: bool) -> Result<()> {
    let plan = plan()?;
    println!("Target preset: `{}`", level.preset());
    println!("Custom rules found: {}", plan.restore.len());
    for a in &plan.restore {
        println!("  will restore: sbx {}", a.join(" "));
    }
    if dry_run {
        println!("\nDry run: nothing was changed.");
        return Ok(());
    }
    println!("\nWARNING: this resets the policy store and STOPS all running sandboxes.");
    if !yes && !confirm("Continue?")? {
        println!("Cancelled.");
        return Ok(());
    }
    println!("{}", apply(level, &plan)?);
    Ok(())
}

fn main() -> Result<()> {
    let Some(command) = Cli::parse().command else {
        return tui::run();
    };
    match command {
        Cmd::Policy { command } => match command {
            PolicyCmd::Set { level, dry_run, yes } => set(level, dry_run, yes),
            PolicyCmd::Show => {
                let status = Command::new("sbx").args(["policy", "ls"]).status()?;
                std::process::exit(status.code().unwrap_or(1));
            }
        },
    }
}
