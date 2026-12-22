use std::fs::File;
use std::io::{BufReader, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::model::{NodeId, NodeKind, Tree};

/// Serializable nested representation for `--json` export and `--import` replay.
#[derive(Debug, Serialize, Deserialize)]
pub struct JsonNode {
    pub name: String,
    pub kind: NodeKind,
    pub flags: u8,
    pub disk_bytes: u64,
    pub apparent_bytes: u64,
    pub item_count: u64,
    pub mtime_secs: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<JsonNode>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub version: u32,
    pub error_count: u64,
    pub root: Option<JsonNode>,
}

#[derive(Debug, Serialize)]
struct NdjsonRow<'a> {
    path: String,
    kind: NodeKind,
    disk_bytes: u64,
    apparent_bytes: u64,
    item_count: u64,
    mtime_secs: i64,
    #[serde(skip_serializing_if = "is_zero")]
    flags: u8,
    #[serde(skip)]
    _marker: std::marker::PhantomData<&'a ()>,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

/// Export `tree` as a structured JSON snapshot.
pub fn write_json(
    tree: &Tree,
    max_depth: Option<usize>,
    min_size: u64,
    apparent: bool,
    out: impl Write,
) -> Result<()> {
    let root = tree
        .root
        .map(|id| to_json_node(tree, id, 0, max_depth, min_size, apparent));
    let snap = Snapshot {
        version: 1,
        error_count: tree.error_count,
        root,
    };
    serde_json::to_writer_pretty(out, &snap)?;
    Ok(())
}

/// Export `tree` as newline-delimited JSON rows.
pub fn write_ndjson(
    tree: &Tree,
    max_depth: Option<usize>,
    min_size: u64,
    apparent: bool,
    mut out: impl Write,
) -> Result<()> {
    if let Some(root) = tree.root {
        write_ndjson_rec(tree, root, 0, max_depth, min_size, apparent, &mut out)?;
    }
    Ok(())
}

fn write_ndjson_rec(
    tree: &Tree,
    id: NodeId,
    depth: usize,
    max_depth: Option<usize>,
    min_size: u64,
    apparent: bool,
    out: &mut impl Write,
) -> Result<()> {
    let node = tree.get(id);
    let size = if apparent {
        node.apparent_bytes
    } else {
        node.disk_bytes
    };
    if size < min_size && depth > 0 {
        return Ok(());
    }

    let row = NdjsonRow {
        path: tree.full_path(id).to_string_lossy().into_owned(),
        kind: node.kind,
        disk_bytes: node.disk_bytes,
        apparent_bytes: node.apparent_bytes,
        item_count: node.item_count,
        mtime_secs: node.mtime_secs,
        flags: node.flags,
        _marker: std::marker::PhantomData,
    };
    serde_json::to_writer(&mut *out, &row)?;
    writeln!(out)?;

    if max_depth.is_none_or(|m| depth < m) {
        for cid in tree.children(id) {
            write_ndjson_rec(tree, cid, depth + 1, max_depth, min_size, apparent, out)?;
        }
    }
    Ok(())
}

fn to_json_node(
    tree: &Tree,
    id: NodeId,
    depth: usize,
    max_depth: Option<usize>,
    min_size: u64,
    apparent: bool,
) -> JsonNode {
    let node = tree.get(id);
    let children = if max_depth.is_none_or(|m| depth < m) {
        tree.children(id)
            .into_iter()
            .filter(|&cid| {
                let c = tree.get(cid);
                let sz = if apparent {
                    c.apparent_bytes
                } else {
                    c.disk_bytes
                };
                sz >= min_size
            })
            .map(|cid| to_json_node(tree, cid, depth + 1, max_depth, min_size, apparent))
            .collect()
    } else {
        Vec::new()
    };

    JsonNode {
        name: tree.name(id).to_string(),
        kind: node.kind,
        flags: node.flags,
        disk_bytes: node.disk_bytes,
        apparent_bytes: node.apparent_bytes,
        item_count: node.item_count,
        mtime_secs: node.mtime_secs,
        children,
    }
}

/// Import a previously exported JSON snapshot into a `Tree`.
pub fn import_snapshot(path: &Path) -> Result<Tree> {
    let file = File::open(path)?;
    let reader = BufReader::new(file);
    let snap: Snapshot = serde_json::from_reader(reader)?;
    let mut tree = Tree::new();
    tree.error_count = snap.error_count;
    if let Some(root) = snap.root {
        let root_id = tree.set_root(
            &root.name,
            root.kind,
            root.disk_bytes,
            root.apparent_bytes,
            root.mtime_secs,
        );
        tree.get_mut(root_id).item_count = root.item_count;
        tree.get_mut(root_id).flags = root.flags;
        for child in root.children {
            insert_json_child(&mut tree, root_id, child);
        }
    }
    Ok(tree)
}

fn insert_json_child(tree: &mut Tree, parent: NodeId, node: JsonNode) {
    let id = tree.add_child(
        parent,
        &node.name,
        node.kind,
        node.flags,
        node.disk_bytes,
        node.apparent_bytes,
        node.mtime_secs,
    );
    tree.get_mut(id).item_count = node.item_count;
    for child in node.children {
        insert_json_child(tree, id, child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

    #[test]
    fn json_snapshot_round_trip() {
        let mut tree = Tree::new();
        let root = tree.set_root("/demo", NodeKind::Directory, 0, 0, 0);
        tree.add_child(root, "file.txt", NodeKind::File, 0, 4096, 12, 100);
        tree.add_to_ancestors(Some(root), 4096, 12, 1);

        let tmp = NamedTempFile::new().unwrap();
        write_json(&tree, None, 0, false, tmp.reopen().unwrap()).unwrap();
        let loaded = import_snapshot(tmp.path()).unwrap();

        let lroot = loaded.root.unwrap();
        assert_eq!(loaded.name(lroot), "/demo");
        assert_eq!(loaded.get(lroot).disk_bytes, 4096);
        assert_eq!(loaded.children(lroot).len(), 1);
    }
}
