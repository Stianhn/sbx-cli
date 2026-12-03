//! Interactive menus, navigated with the arrow keys or vim bindings.

use crate::approvals::{Approval, Choice};
use crate::git::{self, Identity};
use crate::{apply, list_approvals, plan, respond, Level, Plan};
use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, List, ListState, Paragraph, Wrap};
use ratatui::{DefaultTerminal, Frame};

const HOME: [&str; 3] = ["Policy level", "Approvals", "Git settings"];
const LEVELS: [(Level, &str); 3] = [
    (Level::All, "all       allow all outbound traffic"),
    (Level::Balanced, "balanced  allow typical development traffic"),
    (Level::None, "none      block all outbound traffic"),
];

struct GitPlan {
    targets: Vec<String>,
    all: bool,
    /// Also share GitHub access. Off unless the user turns it on.
    token: bool,
}

enum Screen {
    Home,
    Levels,
    ConfirmLevel(Level, Plan),
    Approvals(Vec<Approval>),
    /// One request and the options `sbx` offers for it.
    Detail(Approval),
    ConfirmRespond(Approval, Choice),
    /// Choose which sandbox gets the host's git identity.
    GitTargets(Identity, Vec<String>),
    ConfirmGit(Identity, GitPlan),
    Message(String),
}

#[derive(Default)]
struct Cursors {
    home: ListState,
    levels: ListState,
    approvals: ListState,
    options: ListState,
    targets: ListState,
}

pub fn run() -> Result<()> {
    let mut terminal = ratatui::init();
    let result = event_loop(&mut terminal);
    ratatui::restore();
    result
}

/// Apply a movement key to a list of `len` items.
fn navigate(state: &mut ListState, len: usize, key: KeyCode) {
    let last = len.saturating_sub(1);
    let current = state.selected().unwrap_or(0);
    let next = match key {
        KeyCode::Down | KeyCode::Char('j') => current + 1,
        KeyCode::Up | KeyCode::Char('k') => current.saturating_sub(1),
        KeyCode::Home | KeyCode::Char('g') => 0,
        KeyCode::End | KeyCode::Char('G') => last,
        _ => current,
    };
    state.select(Some(next.min(last)));
}

fn is_select(key: KeyCode) -> bool {
    matches!(key, KeyCode::Enter | KeyCode::Right | KeyCode::Char('l'))
}

fn is_back(key: KeyCode) -> bool {
    matches!(key, KeyCode::Esc | KeyCode::Left | KeyCode::Char('h'))
}

fn load_approvals(cursor: &mut ListState) -> Screen {
    match list_approvals() {
        Ok(items) => {
            let selected = cursor.selected().unwrap_or(0);
            cursor.select(Some(selected.min(items.len().saturating_sub(1))));
            Screen::Approvals(items)
        }
        Err(e) => Screen::Message(format!("Error: {e:#}")),
    }
}

fn load_git(cursor: &mut ListState) -> Screen {
    match git::host_identity().and_then(|id| Ok((id, git::sandboxes()?))) {
        Ok((_, names)) if names.is_empty() => Screen::Message("No sandboxes found.".into()),
        Ok((id, names)) => {
            cursor.select(Some(0));
            Screen::GitTargets(id, names)
        }
        Err(e) => Screen::Message(format!("Error: {e:#}")),
    }
}

fn event_loop(terminal: &mut DefaultTerminal) -> Result<()> {
    let mut screen = Screen::Home;
    let mut c = Cursors::default();
    c.home.select(Some(0));
    c.levels.select(Some(0));
    loop {
        terminal.draw(|f| draw(f, &screen, &mut c))?;
        let Event::Key(event) = event::read()? else { continue };
        if event.kind != KeyEventKind::Press {
            continue;
        }
        let key = event.code;
        if key == KeyCode::Char('q')
            || (key == KeyCode::Char('c') && event.modifiers.contains(KeyModifiers::CONTROL))
        {
            return Ok(());
        }
        screen = match screen {
            Screen::Home => {
                navigate(&mut c.home, HOME.len(), key);
                if key == KeyCode::Esc {
                    return Ok(());
                } else if !is_select(key) {
                    Screen::Home
                } else if c.home.selected() == Some(0) {
                    Screen::Levels
                } else if c.home.selected() == Some(2) {
                    load_git(&mut c.targets)
                } else {
                    c.approvals.select(Some(0));
                    load_approvals(&mut c.approvals)
                }
            }
            Screen::Levels => {
                navigate(&mut c.levels, LEVELS.len(), key);
                if is_back(key) {
                    Screen::Home
                } else if is_select(key) {
                    let level = LEVELS[c.levels.selected().unwrap_or(0)].0;
                    match plan() {
                        Ok(p) => Screen::ConfirmLevel(level, p),
                        Err(e) => Screen::Message(format!("Error: {e:#}")),
                    }
                } else {
                    Screen::Levels
                }
            }
            // Only `y` applies; Enter is ignored so a double press can't confirm.
            Screen::ConfirmLevel(level, p) => match key {
                KeyCode::Char('y') => {
                    let busy = Screen::Message("Applying...".into());
                    terminal.draw(|f| draw(f, &busy, &mut c))?;
                    Screen::Message(apply(level, &p).unwrap_or_else(|e| format!("Error: {e:#}")))
                }
                KeyCode::Char('n') => Screen::Levels,
                k if is_back(k) => Screen::Levels,
                _ => Screen::ConfirmLevel(level, p),
            },
            Screen::Approvals(items) => {
                navigate(&mut c.approvals, items.len(), key);
                if is_back(key) {
                    Screen::Home
                } else if key == KeyCode::Char('r') {
                    load_approvals(&mut c.approvals)
                } else if let Some(a) = c
                    .approvals
                    .selected()
                    .and_then(|i| items.get(i))
                    .filter(|_| is_select(key))
                {
                    c.options.select(Some(0));
                    Screen::Detail(a.clone())
                } else {
                    Screen::Approvals(items)
                }
            }
            Screen::Detail(a) => {
                navigate(&mut c.options, a.options.len(), key);
                if is_back(key) {
                    load_approvals(&mut c.approvals)
                } else if let Some(o) = c
                    .options
                    .selected()
                    .and_then(|i| a.options.get(i))
                    .filter(|_| is_select(key))
                    .cloned()
                {
                    Screen::ConfirmRespond(a, o)
                } else {
                    Screen::Detail(a)
                }
            }
            Screen::ConfirmRespond(a, o) => match key {
                KeyCode::Char('y') => match respond(&a.id, &o.id) {
                    // Back to the refreshed list, ready for the next request.
                    Ok(()) => load_approvals(&mut c.approvals),
                    Err(e) => Screen::Message(format!("Error: {e:#}")),
                },
                KeyCode::Char('n') => Screen::Detail(a),
                k if is_back(k) => Screen::Detail(a),
                _ => Screen::ConfirmRespond(a, o),
            },
            Screen::GitTargets(id, names) => {
                // Row 0 is "all sandboxes"; the rest follow `names`.
                navigate(&mut c.targets, names.len() + 1, key);
                if is_back(key) {
                    Screen::Home
                } else if is_select(key) {
                    let row = c.targets.selected().unwrap_or(0);
                    let targets = match row {
                        0 => names,
                        i => vec![names[i - 1].clone()],
                    };
                    Screen::ConfirmGit(id, GitPlan { targets, all: row == 0, token: false })
                } else {
                    Screen::GitTargets(id, names)
                }
            }
            Screen::ConfirmGit(id, mut p) => match key {
                KeyCode::Char('y') => {
                    let busy = Screen::Message("Applying...".into());
                    terminal.draw(|f| draw(f, &busy, &mut c))?;
                    let mut report = git::share(&p.targets, &id);
                    if p.token {
                        let sandbox = (!p.all).then(|| p.targets[0].as_str());
                        report = format!("{report}\n{}", git::share_token(sandbox));
                    }
                    Screen::Message(report)
                }
                KeyCode::Char('n') => load_git(&mut c.targets),
                k if is_back(k) => load_git(&mut c.targets),
                KeyCode::Char('t') => {
                    p.token = !p.token;
                    Screen::ConfirmGit(id, p)
                }
                _ => Screen::ConfirmGit(id, p),
            },
            Screen::Message(_) => Screen::Home,
        };
    }
}

fn menu<'a>(
    f: &mut Frame,
    area: Rect,
    title: &str,
    help: &str,
    items: impl IntoIterator<Item = String> + 'a,
    state: &mut ListState,
) {
    let list = List::new(items)
        .block(Block::bordered().title(format!(" {title} ")).title_bottom(format!(" {help} ")))
        .highlight_symbol("> ")
        .highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    f.render_stateful_widget(list, area, state);
}

fn message(f: &mut Frame, area: Rect, text: String, help: &str) {
    let block = Block::bordered().title(" sbx-cli ").title_bottom(format!(" {help} "));
    f.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }).block(block), area);
}

fn describe(a: &Approval) -> String {
    format!(
        "{}\nSandbox: {}\nRequested: {}\n{}",
        a.title, a.sandbox, a.created_at, a.detail
    )
}

fn draw(f: &mut Frame, screen: &Screen, c: &mut Cursors) {
    let area = f.area();
    match screen {
        Screen::Home => menu(
            f,
            area,
            "sbx-cli",
            "↑↓/jk move · enter/l select · q quit",
            HOME.map(String::from),
            &mut c.home,
        ),
        Screen::Levels => menu(
            f,
            area,
            "Global network policy",
            "↑↓/jk move · enter/l select · h/esc back · q quit",
            LEVELS.map(|(_, label)| label.to_string()),
            &mut c.levels,
        ),
        Screen::ConfirmLevel(level, p) => {
            let mut text = format!(
                "Switch to `{}`?\n\nThis resets the policy store and STOPS all running sandboxes.\n\nRules to restore: {}\n",
                level.preset(),
                p.restore.len()
            );
            for a in &p.restore {
                text.push_str(&format!("  sbx {}\n", a.join(" ")));
            }
            message(f, area, text, "y apply · n/esc back");
        }
        Screen::Approvals(items) if items.is_empty() => message(
            f,
            area,
            "No pending approvals.".into(),
            "r refresh · h/esc back · q quit",
        ),
        Screen::Approvals(items) => menu(
            f,
            area,
            &format!("Pending approvals ({})", items.len()),
            "↑↓/jk move · enter/l open · r refresh · h/esc back · q quit",
            items.iter().map(|a| format!("{:<20} {}", a.sandbox, a.title)),
            &mut c.approvals,
        ),
        Screen::Detail(a) => {
            let [top, bottom] =
                Layout::vertical([Constraint::Min(6), Constraint::Length(a.options.len() as u16 + 2)])
                    .areas(area);
            message(f, top, describe(a), "request");
            menu(
                f,
                bottom,
                "Respond",
                "↑↓/jk move · enter/l choose · h/esc back",
                a.options.iter().map(|o| format!("{} ({})", o.label, o.id)),
                &mut c.options,
            );
        }
        Screen::ConfirmRespond(a, o) => message(
            f,
            area,
            format!("Send `{}` for this request?\n\n{}", o.id, describe(a)),
            "y send · n/esc back",
        ),
        Screen::GitTargets(id, names) => menu(
            f,
            area,
            &format!("Share {} <{}> with", id.name, id.email),
            "↑↓/jk move · enter/l select · h/esc back · q quit",
            std::iter::once("All sandboxes".to_string()).chain(names.iter().cloned()),
            &mut c.targets,
        ),
        Screen::ConfirmGit(id, p) => {
            let token = match (p.token, p.all) {
                (false, _) => "[ ] GitHub token: not shared",
                (true, false) => "[x] GitHub token: this sandbox, from `gh auth token`.\n    Replaces its existing GitHub secret. The agent there can do\n    anything the token allows.",
                (true, true) => "[x] GitHub token: GLOBAL, from `gh auth token`.\n    Replaces the existing global GitHub secret. Every sandbox can do\n    anything the token allows. Existing sandboxes may need recreating.",
            };
            message(
                f,
                area,
                format!(
                    "Set git identity\n\n  user.name   {}\n  user.email  {}\n\nin these sandboxes (stopped ones will be started):\n  {}\n\n{token}",
                    id.name,
                    id.email,
                    p.targets.join("\n  ")
                ),
                "t toggle token · y apply · n/esc back",
            );
        }
        Screen::Message(m) => message(f, area, m.clone(), "any key: main menu · q quit"),
    }
}
