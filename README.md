# sbx-cli

A terminal menu for managing [Docker Sandboxes](https://docs.docker.com/ai/sandboxes/) (`sbx`) settings, navigated with the arrow keys or vim bindings.

This is an early version and not an official Docker tool.

## Requirements

Run `sbx-cli` on your **host machine**, not inside a sandbox. An agent with access to it could approve its own network requests.

| Tool | Needed for |
|---|---|
| [`sbx`](https://docs.docker.com/ai/sandboxes/) | Everything. Must be on your `PATH`. |
| [`git`](https://git-scm.com/) | Git settings. `user.name` and `user.email` must be set globally. |
| [GitHub CLI `gh`](https://cli.github.com/) | Only for sharing a GitHub token. Must be logged in (`gh auth login`). |
| [Rust](https://rustup.rs/) 1.89 or newer | Building from source. |

Check your setup:

```bash
sbx --version
git config --global user.name
git config --global user.email
gh auth status   # only for token sharing
```

## Install

```bash
cargo install --git https://github.com/Stianhn/sbx-cli
```

Or from a clone of the repository:

```bash
cargo install --path .
```

Cargo installs to `~/.cargo/bin`, which must be on your `PATH`.

## Usage

```bash
sbx-cli
```

| Key | Action |
|---|---|
| `↑` `↓` or `k` `j` | Move |
| `g` / `G` | Jump to top / bottom |
| `Enter`, `→` or `l` | Select |
| `Esc`, `←` or `h` | Back |
| `y` / `n` | Confirm / cancel |
| `r` | Refresh the approvals list |
| `t` | Include or exclude the GitHub token (Git settings) |
| `q` or `Ctrl+C` | Quit |

### Policy level

Sets the global network policy.

| Level | `sbx` preset |
|---|---|
| `all` | `allow-all` |
| `balanced` | `balanced` |
| `none` | `deny-all` |

> **Warning:** changing the level runs `sbx policy reset`, which **stops all running sandboxes**.

Your own network rules, including those created by approvals, are restored afterwards. The previous rules are first backed up to `sbx-cli/backups/` in your user config directory (`~/.config` on Linux). If a rule can't be restored, such as a custom filesystem rule, nothing is changed.

### Approvals

Lists pending approval requests. Open one to see its details and send any of the options `sbx` offers for it.

### Git settings

Sets your host's git name and email in one sandbox or all existing ones. Stopped sandboxes are started. Sandboxes created later are not updated automatically.

Press `t` to also share GitHub access (off by default). This runs `sbx secret set github --command 'gh auth token'`, so `sbx-cli` never handles the token itself.

- It **replaces** any existing GitHub secret in the chosen scope.
- Agents in those sandboxes can do **anything the token allows**. A normal `gh` login often covers all your repositories.
- "All sandboxes" sets a global secret; existing sandboxes may need to be recreated.

## Scripting

The policy level is also available without the menu:

```bash
sbx-cli policy set balanced --dry-run
sbx-cli policy set balanced [--yes]
sbx-cli policy show
```

## Development

```bash
cargo test
cargo run
```
