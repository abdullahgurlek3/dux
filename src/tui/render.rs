use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph};

use crate::model::{FLAG_ERROR, FLAG_HARDLINK_DUP, NodeKind, format_bytes};
use super::state::TuiState;

/// Render the entire TUI frame.
pub fn draw(frame: &mut Frame, state: &TuiState) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(5),
            Constraint::Length(2),
        ])
        .split(frame.area());

    draw_header(frame, state, chunks[0]);
    draw_list(frame, state, chunks[1]);
    draw_footer(frame, state, chunks[2]);

    if state.show_info_modal {
        draw_info_modal(frame, state);
    } else if state.show_help_modal {
        draw_help_modal(frame);
    }
}

fn draw_header(frame: &mut Frame, state: &TuiState, area: Rect) {
    let mode = if state.apparent { "Apparent" } else { "Disk" };
    let sort_dir = if state.reverse { "asc" } else { "desc" };

    let title_line = if state.scanning {
        format!(
            " dux (read-only) | Scanning... {} entries ({}) ",
            state.entries_scanned,
            format_bytes(state.bytes_scanned, state.si)
        )
    } else if let (Some(tree), Some(dir)) = (&state.tree, state.current_dir) {
        let node = tree.get(dir);
        let total = if state.apparent {
            node.apparent_bytes
        } else {
            node.disk_bytes
        };
        format!(
            " {} | Total: {} | Items: {} | Mode: {} | Sort: {} ({}) ",
            tree.full_path(dir).display(),
            format_bytes(total, state.si),
            node.item_count,
            mode,
            state.sort.label(),
            sort_dir
        )
    } else {
        " dux (read-only) ".to_string()
    };

    let header = Paragraph::new(title_line).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" dux — Read-Only Disk Analyzer "),
    );
    frame.render_widget(header, area);
}

fn draw_list(frame: &mut Frame, state: &TuiState, area: Rect) {
    if state.scanning {
        let msg = Paragraph::new("Scanning filesystem in background... Press 'q' to cancel.")
            .block(Block::default().borders(Borders::ALL));
        frame.render_widget(msg, area);
        return;
    }

    let (Some(tree), Some(dir)) = (&state.tree, state.current_dir) else {
        let empty = Paragraph::new("No data.").block(Block::default().borders(Borders::ALL));
        frame.render_widget(empty, area);
        return;
    };

    let parent_node = tree.get(dir);
    let parent_total = if state.apparent {
        parent_node.apparent_bytes
    } else {
        parent_node.disk_bytes
    };

    let items: Vec<ListItem> = state
        .visible_children
        .iter()
        .map(|&id| {
            let node = tree.get(id);
            let bytes = if state.apparent {
                node.apparent_bytes
            } else {
                node.disk_bytes
            };
            let pct = if parent_total > 0 {
                (bytes as f64 / parent_total as f64) * 100.0
            } else {
                0.0
            };
            let bar = pct_bar(pct, 10);
            let mark = if state.marked.contains(&id) { "*" } else { " " };
            let name = tree.name(id);
            let err = if node.flags & FLAG_ERROR != 0 {
                " !"
            } else if node.flags & FLAG_HARDLINK_DUP != 0 {
                " (hl)"
            } else {
                ""
            };

            let name_style = match node.kind {
                NodeKind::Directory => Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
                NodeKind::Symlink => Style::default().fg(Color::Magenta),
                NodeKind::File | NodeKind::Other => Style::default(),
            };

            let items_col = if state.show_items {
                format!("{:>8}  ", node.item_count)
            } else {
                String::new()
            };

            let line = Line::from(vec![
                Span::styled(mark, Style::default().fg(Color::Yellow)),
                Span::raw(format!(" {:>10}  [{bar}] {:>5.1}%  {items_col}", format_bytes(bytes, state.si), pct)),
                Span::styled(format!("{name}{}{err}", node.kind.suffix()), name_style),
            ]);
            ListItem::new(line)
        })
        .collect();

    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL))
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        );

    let mut list_state = ListState::default();
    if !state.visible_children.is_empty() {
        list_state.select(Some(state.cursor));
    }
    frame.render_stateful_widget(list, area, &mut list_state);
}

fn draw_footer(frame: &mut Frame, state: &TuiState, area: Rect) {
    let filter_str = if state.filter_active {
        format!("Filter: {}_ (Enter/Esc)", state.filter)
    } else if !state.filter.is_empty() {
        format!("Filter: '{}' (/ to edit)", state.filter)
    } else {
        "j/k:Move  l/Enter:Open  h:Up  s:Sort  r:Rev  a:Size  /:Filter  o/f:Finder  O:Dir  t:Term  ?:Help  q:Quit".to_string()
    };

    let (marked_cnt, marked_bytes) = state.marked_summary();
    let err_cnt = state.tree.as_ref().map_or(0, |t| t.error_count);
    let status = format!(
        "Marked: {} ({}) | Errors: {}",
        marked_cnt,
        format_bytes(marked_bytes, state.si),
        err_cnt
    );

    let footer = Paragraph::new(vec![Line::from(filter_str), Line::from(status)]);
    frame.render_widget(footer, area);
}

fn draw_info_modal(frame: &mut Frame, state: &TuiState) {
    let (Some(tree), Some(sel)) = (&state.tree, state.selected()) else {
        return;
    };
    let node = tree.get(sel);
    let lines = vec![
        Line::from(format!("Path: {}", tree.full_path(sel).display())),
        Line::from(format!("Kind: {:?}", node.kind)),
        Line::from(format!("Disk Size: {} ({} B)", format_bytes(node.disk_bytes, state.si), node.disk_bytes)),
        Line::from(format!("Apparent Size: {} ({} B)", format_bytes(node.apparent_bytes, state.si), node.apparent_bytes)),
        Line::from(format!("Items: {}", node.item_count)),
        Line::from(format!("Modified (unix): {}", node.mtime_secs)),
        Line::from("Press 'i' or 'Esc' to close"),
    ];

    let area = centered_rect(70, 45, frame.area());
    frame.render_widget(Clear, area);
    let modal = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Entry Metadata (Read-Only) "),
    );
    frame.render_widget(modal, area);
}

fn draw_help_modal(frame: &mut Frame) {
    let lines = vec![
        Line::from("Navigation:"),
        Line::from("  j / Down, k / Up          Move cursor down / up"),
        Line::from("  g / Home, G / End         Jump to top / bottom"),
        Line::from("  PgUp/PgDn, Ctrl+u/d       Page up / down"),
        Line::from("  l / Right / Enter         Open selected directory"),
        Line::from("  h / Left / Backspace      Go to parent directory"),
        Line::from("View & Filter:"),
        Line::from("  s / r                     Cycle sort key / reverse order"),
        Line::from("  a / c                     Toggle disk vs apparent / item count"),
        Line::from("  /                         Incremental filter (Esc clears)"),
        Line::from("  Space                     Mark entry (sums marked sizes)"),
        Line::from("  i                         Show entry metadata"),
        Line::from("Actions (Read-Only):"),
        Line::from("  o / f                     Open selected in Finder / file manager"),
        Line::from("  O                         Open current directory in Finder"),
        Line::from("  t                         Open terminal at directory"),
        Line::from("  R                         Rescan"),
        Line::from("  ?                         Toggle this shortcuts help"),
        Line::from("  q / Ctrl+c                Quit"),
    ];

    let area = centered_rect(72, 75, frame.area());
    frame.render_widget(Clear, area);
    let modal = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Keyboard Shortcuts (Press ? or Esc to close) "),
    );
    frame.render_widget(modal, area);
}

fn pct_bar(pct: f64, width: usize) -> String {
    let filled = ((pct / 100.0) * width as f64).round() as usize;
    let filled = filled.min(width);
    format!("{}{}", "█".repeat(filled), "░".repeat(width - filled))
}

fn centered_rect(pct_x: u16, pct_y: u16, r: Rect) -> Rect {
    let vert = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - pct_y) / 2),
            Constraint::Percentage(pct_y),
            Constraint::Percentage((100 - pct_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - pct_x) / 2),
            Constraint::Percentage(pct_x),
            Constraint::Percentage((100 - pct_x) / 2),
        ])
        .split(vert[1])[1]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::SortKey;
    use crate::model::Tree;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn renders_tree_with_test_backend() {
        let mut tree = Tree::new();
        let root = tree.set_root("/demo", NodeKind::Directory, 0, 0, 0);
        tree.add_child(root, "alpha.txt", NodeKind::File, 0, 4096, 128, 0);
        tree.add_to_ancestors(Some(root), 4096, 128, 1);

        let mut state = TuiState::new(SortKey::Size, false, false, false, 0);
        state.set_tree(tree);

        let backend = TestBackend::new(80, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, &state)).unwrap();

        let buf = terminal.backend().buffer();
        let content: String = buf.content().iter().map(|c| c.symbol()).collect();
        assert!(content.contains("alpha.txt"));
        assert!(content.contains("Read-Only"));
    }
}
