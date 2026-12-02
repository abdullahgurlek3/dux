use std::collections::HashSet;

use crate::cli::SortKey;
use crate::model::{NodeId, NodeKind, Tree};

/// Interactive TUI application state.
pub struct TuiState {
    pub tree: Option<Tree>,
    pub current_dir: Option<NodeId>,
    pub visible_children: Vec<NodeId>,
    pub cursor: usize,
    pub marked: HashSet<NodeId>,
    pub sort: SortKey,
    pub reverse: bool,
    pub apparent: bool,
    pub show_items: bool,
    pub si: bool,
    pub filter: String,
    pub filter_active: bool,
    pub show_info_modal: bool,
    pub show_help_modal: bool,
    pub scanning: bool,
    pub entries_scanned: u64,
    pub bytes_scanned: u64,
    pub min_size: u64,
}

impl TuiState {
    pub fn new(sort: SortKey, reverse: bool, apparent: bool, si: bool, min_size: u64) -> Self {
        Self {
            tree: None,
            current_dir: None,
            visible_children: Vec::new(),
            cursor: 0,
            marked: HashSet::new(),
            sort,
            reverse,
            apparent,
            show_items: true,
            si,
            filter: String::new(),
            filter_active: false,
            show_info_modal: false,
            show_help_modal: false,
            scanning: true,
            entries_scanned: 0,
            bytes_scanned: 0,
            min_size,
        }
    }

    pub fn set_tree(&mut self, tree: Tree) {
        let root = tree.root;
        self.tree = Some(tree);
        self.current_dir = root;
        self.marked.clear();
        self.cursor = 0;
        self.scanning = false;
        self.refresh_children();
    }

    pub fn refresh_children(&mut self) {
        let (Some(tree), Some(dir)) = (&self.tree, self.current_dir) else {
            self.visible_children.clear();
            self.cursor = 0;
            return;
        };

        let filter_lower = self.filter.to_ascii_lowercase();
        let mut kids = tree.sorted_children(dir, self.sort, self.reverse);
        kids.retain(|&id| {
            let node = tree.get(id);
            let sz = if self.apparent {
                node.apparent_bytes
            } else {
                node.disk_bytes
            };
            if sz < self.min_size {
                return false;
            }
            if !filter_lower.is_empty() {
                return tree.name(id).to_ascii_lowercase().contains(&filter_lower);
            }
            true
        });
        self.visible_children = kids;
        if self.cursor >= self.visible_children.len() {
            self.cursor = self.visible_children.len().saturating_sub(1);
        }
    }

    pub fn selected(&self) -> Option<NodeId> {
        self.visible_children.get(self.cursor).copied()
    }

    pub fn move_down(&mut self, step: usize) {
        if self.visible_children.is_empty() {
            return;
        }
        self.cursor = (self.cursor + step).min(self.visible_children.len() - 1);
    }

    pub fn move_up(&mut self, step: usize) {
        self.cursor = self.cursor.saturating_sub(step);
    }

    pub fn move_top(&mut self) {
        self.cursor = 0;
    }

    pub fn move_bottom(&mut self) {
        self.cursor = self.visible_children.len().saturating_sub(1);
    }

    pub fn enter_selected(&mut self) {
        let (Some(tree), Some(sel)) = (&self.tree, self.selected()) else {
            return;
        };
        if tree.get(sel).kind == NodeKind::Directory {
            self.current_dir = Some(sel);
            self.cursor = 0;
            self.filter.clear();
            self.filter_active = false;
            self.refresh_children();
        }
    }

    pub fn go_parent(&mut self) {
        let (Some(tree), Some(dir)) = (&self.tree, self.current_dir) else {
            return;
        };
        if let Some(parent) = tree.get(dir).parent {
            self.current_dir = Some(parent);
            self.filter.clear();
            self.filter_active = false;
            self.refresh_children();
            if let Some(pos) = self.visible_children.iter().position(|&id| id == dir) {
                self.cursor = pos;
            } else {
                self.cursor = 0;
            }
        }
    }

    pub fn toggle_mark(&mut self) {
        if let Some(sel) = self.selected() {
            if !self.marked.remove(&sel) {
                self.marked.insert(sel);
            }
        }
    }

    pub fn marked_summary(&self) -> (usize, u64) {
        let Some(tree) = &self.tree else {
            return (0, 0);
        };
        let total = self
            .marked
            .iter()
            .map(|&id| {
                let n = tree.get(id);
                if self.apparent {
                    n.apparent_bytes
                } else {
                    n.disk_bytes
                }
            })
            .sum();
        (self.marked.len(), total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigation_and_marking() {
        let mut tree = Tree::new();
        let root = tree.set_root("/root", NodeKind::Directory, 0, 0, 0);
        let dir = tree.add_child(root, "docs", NodeKind::Directory, 0, 200, 200, 0);
        let f1 = tree.add_child(dir, "readme.md", NodeKind::File, 0, 200, 200, 0);
        let _f2 = tree.add_child(root, "big.bin", NodeKind::File, 0, 500, 500, 0);
        tree.add_to_ancestors(Some(root), 700, 700, 2);

        let mut state = TuiState::new(SortKey::Size, false, false, false, 0);
        state.set_tree(tree);
        assert_eq!(state.visible_children.len(), 2);

        state.toggle_mark();
        assert_eq!(state.marked_summary(), (1, 500));

        state.move_down(1);
        state.enter_selected();
        assert_eq!(state.current_dir, Some(dir));
        assert_eq!(state.selected(), Some(f1));

        state.go_parent();
        assert_eq!(state.current_dir, Some(root));
    }
}
