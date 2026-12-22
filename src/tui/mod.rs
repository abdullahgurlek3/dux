pub mod render;
pub mod state;

use std::io;
use std::path::PathBuf;
use std::process::Command;

use crossterm::event::{Event, EventStream, KeyCode, KeyEvent, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode};
use futures::StreamExt;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::cli::SortKey;
use crate::error::Result;
use crate::model::{NodeKind, Tree};
use crate::scanner::{ScanConfig, ScanEvent, scan_async};
use state::TuiState;

/// Launch the interactive TUI, either streaming a live scan or displaying an imported tree.
pub async fn run_tui(
    paths: Vec<PathBuf>,
    scan_config: Option<ScanConfig>,
    initial_tree: Option<Tree>,
    sort: SortKey,
    reverse: bool,
    apparent: bool,
    si: bool,
    min_size: u64,
) -> Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let res = run_event_loop(
        &mut terminal,
        paths,
        scan_config,
        initial_tree,
        sort,
        reverse,
        apparent,
        si,
        min_size,
    )
    .await;

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;
    res
}

#[allow(clippy::too_many_arguments)]
async fn run_event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    paths: Vec<PathBuf>,
    scan_config: Option<ScanConfig>,
    initial_tree: Option<Tree>,
    sort: SortKey,
    reverse: bool,
    apparent: bool,
    si: bool,
    min_size: u64,
) -> Result<()> {
    let mut state = TuiState::new(sort, reverse, apparent, si, min_size);
    let (tx, mut rx) = mpsc::channel::<ScanEvent>(64);
    let mut cancel = CancellationToken::new();

    if let Some(tree) = initial_tree {
        state.set_tree(tree);
    } else if let Some(cfg) = scan_config.clone() {
        spawn_scan(paths.clone(), cfg, tx.clone(), cancel.clone());
    }

    let mut events = EventStream::new();

    loop {
        terminal.draw(|f| render::draw(f, &state))?;

        tokio::select! {
            Some(scan_ev) = rx.recv() => {
                match scan_ev {
                    ScanEvent::Progress { entries_scanned, bytes_scanned } => {
                        state.entries_scanned = entries_scanned;
                        state.bytes_scanned = bytes_scanned;
                    }
                    ScanEvent::Finished(tree) => {
                        state.set_tree(tree);
                    }
                    ScanEvent::Cancelled => {}
                }
            }
            Some(Ok(ev)) = events.next() => {
                if let Event::Key(key) = ev {
                    match handle_key(&mut state, key) {
                        KeyAction::Continue => {}
                        KeyAction::Quit => {
                            cancel.cancel();
                            break;
                        }
                        KeyAction::Rescan => {
                            if let Some(cfg) = scan_config.clone() {
                                cancel.cancel();
                                cancel = CancellationToken::new();
                                state.scanning = true;
                                state.entries_scanned = 0;
                                state.bytes_scanned = 0;
                                let target = state
                                    .tree
                                    .as_ref()
                                    .and_then(|_| Some(paths.clone()))
                                    .unwrap_or_else(|| paths.clone());
                                spawn_scan(target, cfg, tx.clone(), cancel.clone());
                            }
                        }
                        KeyAction::OpenSelected => {
                            if let Some(tree) = &state.tree {
                                if let Some(target) = state.selected().or(state.current_dir) {
                                    let is_dir = tree.get(target).kind == NodeKind::Directory;
                                    open_in_file_manager(&tree.full_path(target), is_dir);
                                }
                            }
                        }
                        KeyAction::OpenCurrentDir => {
                            if let (Some(tree), Some(dir)) = (&state.tree, state.current_dir) {
                                open_in_file_manager(&tree.full_path(dir), true);
                            }
                        }
                        KeyAction::OpenTerminal => {
                            if let Some(tree) = &state.tree {
                                if let Some(target) = state.selected().or(state.current_dir) {
                                    let path = tree.full_path(target);
                                    let dir = if tree.get(target).kind == NodeKind::Directory {
                                        path.as_path()
                                    } else {
                                        path.parent().unwrap_or(path.as_path())
                                    };
                                    open_in_terminal(dir);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

fn spawn_scan(
    paths: Vec<PathBuf>,
    config: ScanConfig,
    tx: mpsc::Sender<ScanEvent>,
    cancel: CancellationToken,
) {
    tokio::spawn(async move {
        let _ = scan_async(paths, config, tx, cancel).await;
    });
}

enum KeyAction {
    Continue,
    Quit,
    Rescan,
    OpenSelected,
    OpenCurrentDir,
    OpenTerminal,
}

fn handle_key(state: &mut TuiState, key: KeyEvent) -> KeyAction {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return KeyAction::Quit;
    }

    if state.show_info_modal {
        if matches!(key.code, KeyCode::Char('i') | KeyCode::Esc | KeyCode::Enter) {
            state.show_info_modal = false;
        }
        return KeyAction::Continue;
    }

    if state.show_help_modal {
        if matches!(
            key.code,
            KeyCode::Char('?') | KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q')
        ) {
            state.show_help_modal = false;
        }
        return KeyAction::Continue;
    }

    if state.filter_active {
        match key.code {
            KeyCode::Esc => {
                state.filter.clear();
                state.filter_active = false;
                state.refresh_children();
            }
            KeyCode::Enter => {
                state.filter_active = false;
            }
            KeyCode::Backspace => {
                state.filter.pop();
                state.refresh_children();
            }
            KeyCode::Char(c) => {
                state.filter.push(c);
                state.refresh_children();
            }
            _ => {}
        }
        return KeyAction::Continue;
    }

    match key.code {
        KeyCode::Char('q') => return KeyAction::Quit,
        KeyCode::Char('j') | KeyCode::Down => state.move_down(1),
        KeyCode::Char('k') | KeyCode::Up => state.move_up(1),
        KeyCode::Char('g') | KeyCode::Home => state.move_top(),
        KeyCode::Char('G') | KeyCode::End => state.move_bottom(),
        KeyCode::PageDown => state.move_down(15),
        KeyCode::PageUp => state.move_up(15),
        KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => state.move_down(15),
        KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => state.move_up(15),
        KeyCode::Char('l') | KeyCode::Right | KeyCode::Enter => state.enter_selected(),
        KeyCode::Char('h') | KeyCode::Left | KeyCode::Backspace => state.go_parent(),
        KeyCode::Char('s') => {
            state.sort = state.sort.next();
            state.refresh_children();
        }
        KeyCode::Char('r') => {
            state.reverse = !state.reverse;
            state.refresh_children();
        }
        KeyCode::Char('a') => {
            state.apparent = !state.apparent;
            state.refresh_children();
        }
        KeyCode::Char('c') => state.show_items = !state.show_items,
        KeyCode::Char('/') => state.filter_active = true,
        KeyCode::Char(' ') => state.toggle_mark(),
        KeyCode::Char('i') => state.show_info_modal = true,
        KeyCode::Char('?') => state.show_help_modal = true,
        KeyCode::Char('R') => return KeyAction::Rescan,
        KeyCode::Char('o') | KeyCode::Char('f') => return KeyAction::OpenSelected,
        KeyCode::Char('O') => return KeyAction::OpenCurrentDir,
        KeyCode::Char('t') => return KeyAction::OpenTerminal,
        _ => {}
    }
    KeyAction::Continue
}

fn open_in_file_manager(path: &std::path::Path, is_dir: bool) {
    #[cfg(target_os = "macos")]
    {
        if is_dir {
            let _ = Command::new("open").arg(path).spawn();
        } else {
            let _ = Command::new("open").arg("-R").arg(path).spawn();
        }
    }

    #[cfg(target_os = "linux")]
    {
        let target = if is_dir {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let _ = Command::new("xdg-open").arg(target).spawn();
    }

    #[cfg(target_os = "windows")]
    {
        if is_dir {
            let _ = Command::new("explorer").arg(path).spawn();
        } else {
            let _ = Command::new("explorer").arg("/select,").arg(path).spawn();
        }
    }
}

fn open_in_terminal(dir: &std::path::Path) {
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").args(["-a", "Terminal"]).arg(dir).spawn();
    }

    #[cfg(target_os = "linux")]
    {
        for term in ["x-terminal-emulator", "gnome-terminal", "konsole", "kitty", "alacritty", "xterm"] {
            if Command::new(term).current_dir(dir).spawn().is_ok() {
                break;
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("cmd")
            .args(["/C", "start", "cmd"])
            .current_dir(dir)
            .spawn();
    }
}
