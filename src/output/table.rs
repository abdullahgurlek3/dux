use std::io::Write;

use crate::cli::SortKey;
use crate::error::Result;
use crate::model::{FLAG_ERROR, NodeId, Tree, format_bytes};

/// Options controlling non-interactive CLI tree output.
pub struct TableOptions {
    pub apparent_size: bool,
    pub max_depth: usize,
    pub limit: usize,
    pub min_size: u64,
    pub sort: SortKey,
    pub reverse: bool,
    pub si: bool,
    pub quiet: bool,
}

/// Write a human-readable tree/table summary of `tree` to `out`.
pub fn write_table(tree: &Tree, opts: &TableOptions, mut out: impl Write) -> Result<()> {
    let Some(root) = tree.root else {
        return Ok(());
    };

    let root_node = tree.get(root);
    let root_bytes = node_bytes(root_node, opts.apparent_size);
    let size_str = format_bytes(root_bytes, opts.si);
    writeln!(
        out,
        "{:>10}  [100.0%]  {}{}",
        size_str,
        tree.name(root),
        root_node.kind.suffix()
    )?;

    write_children(tree, root, root_bytes, 1, "", opts, &mut out)?;

    if !opts.quiet && tree.error_count > 0 {
        eprintln!(
            "dux: {} path(s) could not be read (permission denied or vanished)",
            tree.error_count
        );
    }
    Ok(())
}

fn write_children(
    tree: &Tree,
    parent: NodeId,
    root_bytes: u64,
    depth: usize,
    prefix: &str,
    opts: &TableOptions,
    out: &mut impl Write,
) -> Result<()> {
    if depth > opts.max_depth {
        return Ok(());
    }

    let kids: Vec<NodeId> = tree
        .sorted_children(parent, opts.sort, opts.reverse)
        .into_iter()
        .filter(|&id| node_bytes(tree.get(id), opts.apparent_size) >= opts.min_size)
        .collect();

    let total = kids.len();
    let shown = total.min(opts.limit);

    for (idx, &cid) in kids.iter().take(shown).enumerate() {
        let is_last = idx + 1 == shown && shown == total;
        let branch = if is_last { "└── " } else { "├── " };
        let child = tree.get(cid);
        let bytes = node_bytes(child, opts.apparent_size);
        let pct = if root_bytes > 0 {
            (bytes as f64 / root_bytes as f64) * 100.0
        } else {
            0.0
        };
        let err_mark = if child.flags & FLAG_ERROR != 0 {
            " !"
        } else {
            ""
        };
        writeln!(
            out,
            "{:>10}  [{:>5.1}%]  {}{}{}{}{}",
            format_bytes(bytes, opts.si),
            pct,
            prefix,
            branch,
            tree.name(cid),
            child.kind.suffix(),
            err_mark
        )?;

        let next_prefix = format!("{prefix}{}", if is_last { "    " } else { "│   " });
        write_children(tree, cid, root_bytes, depth + 1, &next_prefix, opts, out)?;
    }

    if total > shown {
        writeln!(
            out,
            "{:>10}  [     ]  {}└── ... ({} more)",
            "",
            prefix,
            total - shown
        )?;
    }

    Ok(())
}

fn node_bytes(node: &crate::model::Node, apparent: bool) -> u64 {
    if apparent {
        node.apparent_bytes
    } else {
        node.disk_bytes
    }
}
