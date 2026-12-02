use std::path::PathBuf;
use serde::{Deserialize, Serialize};
use crate::cli::SortKey;

pub const FLAG_ERROR: u8 = 1 << 0;
pub const FLAG_HARDLINK_DUP: u8 = 1 << 1;

/// Compact index into the `Tree` node arena.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodeId(pub u32);

/// Filesystem entry kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeKind {
    File,
    Directory,
    Symlink,
    Other,
}

impl NodeKind {
    pub fn suffix(self) -> &'static str {
        match self {
            Self::Directory => "/",
            Self::Symlink => "@",
            Self::File | Self::Other => "",
        }
    }
}

/// Compact metadata node stored in a flat `Vec<Node>`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub parent: Option<NodeId>,
    pub first_child: Option<NodeId>,
    pub next_sibling: Option<NodeId>,
    pub name_offset: u32,
    pub name_len: u16,
    pub kind: NodeKind,
    pub flags: u8,
    pub disk_bytes: u64,
    pub apparent_bytes: u64,
    pub item_count: u64,
    pub mtime_secs: i64,
}

/// Arena-backed filesystem tree with a packed UTF-8 name buffer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub names: Vec<u8>,
    pub root: Option<NodeId>,
    pub error_count: u64,
}

impl Default for Tree {
    fn default() -> Self {
        Self::new()
    }
}

impl Tree {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            names: Vec::new(),
            root: None,
            error_count: 0,
        }
    }

    fn alloc_name(&mut self, name: &str) -> (u32, u16) {
        let offset = self.names.len() as u32;
        let bytes = name.as_bytes();
        let len = bytes.len().min(u16::MAX as usize) as u16;
        self.names.extend_from_slice(&bytes[..len as usize]);
        (offset, len)
    }

    /// Create the root node of the tree.
    pub fn set_root(
        &mut self,
        name: &str,
        kind: NodeKind,
        disk_bytes: u64,
        apparent_bytes: u64,
        mtime_secs: i64,
    ) -> NodeId {
        let (name_offset, name_len) = self.alloc_name(name);
        let id = NodeId(self.nodes.len() as u32);
        self.nodes.push(Node {
            parent: None,
            first_child: None,
            next_sibling: None,
            name_offset,
            name_len,
            kind,
            flags: 0,
            disk_bytes,
            apparent_bytes,
            item_count: u64::from(kind != NodeKind::Directory),
            mtime_secs,
        });
        self.root = Some(id);
        id
    }

    /// Append a child node under `parent` and return its `NodeId`.
    #[allow(clippy::too_many_arguments)]
    pub fn add_child(
        &mut self,
        parent: NodeId,
        name: &str,
        kind: NodeKind,
        flags: u8,
        disk_bytes: u64,
        apparent_bytes: u64,
        mtime_secs: i64,
    ) -> NodeId {
        let (name_offset, name_len) = self.alloc_name(name);
        let id = NodeId(self.nodes.len() as u32);
        let first_child = self.nodes[parent.0 as usize].first_child;
        self.nodes.push(Node {
            parent: Some(parent),
            first_child: None,
            next_sibling: first_child,
            name_offset,
            name_len,
            kind,
            flags,
            disk_bytes,
            apparent_bytes,
            item_count: u64::from(kind != NodeKind::Directory),
            mtime_secs,
        });
        self.nodes[parent.0 as usize].first_child = Some(id);
        id
    }

    pub fn get(&self, id: NodeId) -> &Node {
        &self.nodes[id.0 as usize]
    }

    pub fn get_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id.0 as usize]
    }

    pub fn name(&self, id: NodeId) -> &str {
        let node = self.get(id);
        let start = node.name_offset as usize;
        let end = start + node.name_len as usize;
        std::str::from_utf8(&self.names[start..end]).unwrap_or("<invalid>")
    }

    /// Reconstruct the full path by walking `parent` links.
    pub fn full_path(&self, id: NodeId) -> PathBuf {
        let mut parts = Vec::new();
        let mut cur = Some(id);
        while let Some(nid) = cur {
            parts.push(self.name(nid));
            cur = self.get(nid).parent;
        }
        parts.reverse();
        let mut path = PathBuf::new();
        for part in parts {
            path.push(part);
        }
        path
    }

    /// Return all direct child IDs of `parent`.
    pub fn children(&self, parent: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut cur = self.get(parent).first_child;
        while let Some(cid) = cur {
            out.push(cid);
            cur = self.get(cid).next_sibling;
        }
        out
    }

    /// Propagate a node's size and item count up its ancestor chain.
    pub fn add_to_ancestors(
        &mut self,
        start_parent: Option<NodeId>,
        disk_bytes: u64,
        apparent_bytes: u64,
        item_count: u64,
    ) {
        let mut cur = start_parent;
        while let Some(pid) = cur {
            let p = self.get_mut(pid);
            p.disk_bytes = p.disk_bytes.saturating_add(disk_bytes);
            p.apparent_bytes = p.apparent_bytes.saturating_add(apparent_bytes);
            p.item_count = p.item_count.saturating_add(item_count);
            cur = p.parent;
        }
    }

    /// Return direct children sorted according to `sort` and `reverse`.
    pub fn sorted_children(&self, parent: NodeId, sort: SortKey, reverse: bool) -> Vec<NodeId> {
        let mut kids = self.children(parent);
        kids.sort_by(|&a, &b| {
            let na = self.get(a);
            let nb = self.get(b);
            let ord = match sort {
                SortKey::Size => nb.disk_bytes.cmp(&na.disk_bytes),
                SortKey::Apparent => nb.apparent_bytes.cmp(&na.apparent_bytes),
                SortKey::Name => self.name(a).to_lowercase().cmp(&self.name(b).to_lowercase()),
                SortKey::Mtime => nb.mtime_secs.cmp(&na.mtime_secs),
                SortKey::Items => nb.item_count.cmp(&na.item_count),
            };
            if reverse { ord.reverse() } else { ord }
        });
        kids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arena_linking_and_ancestors() {
        let mut tree = Tree::new();
        let root = tree.set_root("/tmp/demo", NodeKind::Directory, 0, 0, 0);
        let sub = tree.add_child(root, "sub", NodeKind::Directory, 0, 0, 0, 10);
        let f1 = tree.add_child(sub, "a.bin", NodeKind::File, 0, 4096, 100, 20);
        tree.add_to_ancestors(Some(sub), 4096, 100, 1);

        assert_eq!(tree.get(root).disk_bytes, 4096);
        assert_eq!(tree.get(root).apparent_bytes, 100);
        assert_eq!(tree.get(root).item_count, 1);
        assert_eq!(tree.full_path(f1), PathBuf::from("/tmp/demo/sub/a.bin"));
    }
}
