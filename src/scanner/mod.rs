pub mod dedup;
pub mod platform;

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use globset::{Glob, GlobSet, GlobSetBuilder};
use rayon::prelude::*;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::cli::Cli;
use crate::error::{DuxError, Result};
use crate::model::{FLAG_ERROR, FLAG_HARDLINK_DUP, NodeId, NodeKind, Tree};
use dedup::InodeTracker;
use platform::{is_hidden, read_entry_meta, should_skip_platform_dir};

/// Configuration for filesystem traversal.
#[derive(Clone)]
pub struct ScanConfig {
    pub one_file_system: bool,
    pub follow_symlinks: bool,
    pub count_hardlinks: bool,
    pub ignore_hidden: bool,
    pub excludes: Option<GlobSet>,
    pub threads: Option<usize>,
}

impl ScanConfig {
    pub fn from_cli(cli: &Cli) -> Result<Self> {
        let excludes = if cli.exclude.is_empty() {
            None
        } else {
            let mut builder = GlobSetBuilder::new();
            for pat in &cli.exclude {
                let glob = Glob::new(pat).map_err(|e| DuxError::InvalidGlob(pat.clone(), e))?;
                builder.add(glob);
            }
            Some(builder.build().map_err(|e| DuxError::InvalidGlob(String::new(), e))?)
        };

        Ok(Self {
            one_file_system: cli.one_file_system,
            follow_symlinks: cli.follow_symlinks,
            count_hardlinks: cli.count_hardlinks,
            ignore_hidden: cli.ignore_hidden,
            excludes,
            threads: cli.threads,
        })
    }
}

/// Progress and completion events emitted by `scan_async`.
#[derive(Debug)]
pub enum ScanEvent {
    Progress {
        entries_scanned: u64,
        bytes_scanned: u64,
    },
    Finished(Tree),
    Cancelled,
}

struct ScannedNode {
    name: String,
    kind: NodeKind,
    flags: u8,
    disk_bytes: u64,
    apparent_bytes: u64,
    item_count: u64,
    mtime_secs: i64,
    children: Vec<ScannedNode>,
}

struct WalkCtx {
    config: ScanConfig,
    hardlinks: InodeTracker,
    visited_dirs: InodeTracker,
    entries: AtomicU64,
    bytes: AtomicU64,
    errors: AtomicU64,
    cancel: CancellationToken,
}

/// Run a parallel scan asynchronously on a `rayon` pool via `spawn_blocking`,
/// streaming periodic progress events to `tx`.
pub async fn scan_async(
    paths: Vec<PathBuf>,
    config: ScanConfig,
    tx: mpsc::Sender<ScanEvent>,
    cancel: CancellationToken,
) -> Result<()> {
    for p in &paths {
        if !p.exists() {
            return Err(DuxError::PathNotFound(p.clone()));
        }
    }

    let ctx = Arc::new(WalkCtx {
        config,
        hardlinks: InodeTracker::new(),
        visited_dirs: InodeTracker::new(),
        entries: AtomicU64::new(0),
        bytes: AtomicU64::new(0),
        errors: AtomicU64::new(0),
        cancel: cancel.clone(),
    });

    let ticker_ctx = ctx.clone();
    let ticker_tx = tx.clone();
    let ticker_cancel = cancel.clone();
    let ticker = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(80));
        loop {
            tokio::select! {
                _ = ticker_cancel.cancelled() => break,
                _ = interval.tick() => {
                    let entries_scanned = ticker_ctx.entries.load(Ordering::Relaxed);
                    let bytes_scanned = ticker_ctx.bytes.load(Ordering::Relaxed);
                    if ticker_tx.send(ScanEvent::Progress { entries_scanned, bytes_scanned }).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    let threads = ctx.config.threads;
    let walk_ctx = ctx.clone();
    let tree_res = tokio::task::spawn_blocking(move || {
        let build_pool = || {
            let mut builder = rayon::ThreadPoolBuilder::new();
            if let Some(n) = threads {
                builder = builder.num_threads(n.max(1));
            }
            builder.build()
        };

        let run = || {
            if paths.len() == 1 {
                let root_path = &paths[0];
                let scanned = scan_root(root_path, &walk_ctx);
                let mut tree = Tree::new();
                if let Some(node) = scanned {
                    let root_name = root_path.to_string_lossy();
                    let root_id = tree.set_root(
                        &root_name,
                        node.kind,
                        node.disk_bytes,
                        node.apparent_bytes,
                        node.mtime_secs,
                    );
                    tree.get_mut(root_id).item_count = node.item_count;
                    tree.get_mut(root_id).flags = node.flags;
                    for child in node.children {
                        insert_scanned(&mut tree, root_id, child);
                    }
                }
                tree.error_count = walk_ctx.errors.load(Ordering::Relaxed);
                tree
            } else {
                let scanned_roots: Vec<(PathBuf, Option<ScannedNode>)> = paths
                    .par_iter()
                    .map(|p| (p.clone(), scan_root(p, &walk_ctx)))
                    .collect();
                let mut tree = Tree::new();
                let root_id = tree.set_root("(multiple)", NodeKind::Directory, 0, 0, 0);
                for (path, maybe_node) in scanned_roots {
                    if let Some(mut node) = maybe_node {
                        node.name = path.to_string_lossy().into_owned();
                        let d = node.disk_bytes;
                        let a = node.apparent_bytes;
                        let c = node.item_count;
                        insert_scanned(&mut tree, root_id, node);
                        tree.add_to_ancestors(Some(root_id), d, a, c);
                    }
                }
                tree.error_count = walk_ctx.errors.load(Ordering::Relaxed);
                tree
            }
        };

        match build_pool() {
            Ok(pool) => pool.install(run),
            Err(_) => run(),
        }
    })
    .await;

    ticker.abort();

    if cancel.is_cancelled() {
        let _ = tx.send(ScanEvent::Cancelled).await;
        return Ok(());
    }

    if let Ok(tree) = tree_res {
        let _ = tx.send(ScanEvent::Finished(tree)).await;
    }
    Ok(())
}

fn scan_root(path: &Path, ctx: &WalkCtx) -> Option<ScannedNode> {
    let meta = match read_entry_meta(path, ctx.config.follow_symlinks) {
        Ok(m) => m,
        Err(_) => {
            ctx.errors.fetch_add(1, Ordering::Relaxed);
            return None;
        }
    };
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    Some(walk_entry(path, name, meta, meta.dev, true, ctx))
}

fn walk_entry(
    path: &Path,
    name: String,
    meta: platform::EntryMeta,
    root_dev: u64,
    is_root: bool,
    ctx: &WalkCtx,
) -> ScannedNode {
    if ctx.cancel.is_cancelled() {
        return ScannedNode {
            name,
            kind: meta.kind,
            flags: 0,
            disk_bytes: 0,
            apparent_bytes: 0,
            item_count: 0,
            mtime_secs: meta.mtime_secs,
            children: Vec::new(),
        };
    }

    ctx.entries.fetch_add(1, Ordering::Relaxed);

    if meta.kind != NodeKind::Directory {
        let mut disk = meta.disk_bytes;
        let mut apparent = meta.apparent_bytes;
        let mut flags = 0;

        if !ctx.config.count_hardlinks && meta.nlink > 1 && !ctx.hardlinks.mark_seen(meta.dev, meta.ino) {
            disk = 0;
            apparent = 0;
            flags |= FLAG_HARDLINK_DUP;
        }

        ctx.bytes.fetch_add(disk, Ordering::Relaxed);
        return ScannedNode {
            name,
            kind: meta.kind,
            flags,
            disk_bytes: disk,
            apparent_bytes: apparent,
            item_count: 1,
            mtime_secs: meta.mtime_secs,
            children: Vec::new(),
        };
    }

    if !is_root && should_skip_platform_dir(path) {
        return empty_dir(name, meta.mtime_secs, 0);
    }

    if ctx.config.one_file_system && meta.dev != root_dev {
        return empty_dir(name, meta.mtime_secs, 0);
    }

    if ctx.config.follow_symlinks && !ctx.visited_dirs.mark_seen(meta.dev, meta.ino) {
        return empty_dir(name, meta.mtime_secs, 0);
    }

    let entries = match fs::read_dir(path) {
        Ok(rd) => rd,
        Err(e) => {
            if e.kind() != ErrorKind::NotFound {
                ctx.errors.fetch_add(1, Ordering::Relaxed);
            }
            return empty_dir(name, meta.mtime_secs, FLAG_ERROR);
        }
    };

    let mut child_inputs = Vec::new();
    for entry_res in entries {
        if ctx.cancel.is_cancelled() {
            break;
        }
        let entry = match entry_res {
            Ok(e) => e,
            Err(_) => {
                ctx.errors.fetch_add(1, Ordering::Relaxed);
                continue;
            }
        };
        let child_name = entry.file_name().to_string_lossy().into_owned();
        if ctx.config.ignore_hidden && is_hidden(&child_name) {
            continue;
        }
        let child_path = entry.path();
        if let Some(ref excludes) = ctx.config.excludes
            && excludes.is_match(&child_path)
        {
            continue;
        }
        child_inputs.push((child_path, child_name));
    }

    let children: Vec<ScannedNode> = child_inputs
        .into_par_iter()
        .filter_map(|(child_path, child_name)| {
            if ctx.cancel.is_cancelled() {
                return None;
            }
            match read_entry_meta(&child_path, ctx.config.follow_symlinks) {
                Ok(child_meta) => Some(walk_entry(
                    &child_path,
                    child_name,
                    child_meta,
                    root_dev,
                    false,
                    ctx,
                )),
                Err(e) => {
                    if e.kind() == ErrorKind::NotFound {
                        None
                    } else {
                        ctx.errors.fetch_add(1, Ordering::Relaxed);
                        Some(ScannedNode {
                            name: child_name,
                            kind: NodeKind::Other,
                            flags: FLAG_ERROR,
                            disk_bytes: 0,
                            apparent_bytes: 0,
                            item_count: 1,
                            mtime_secs: 0,
                            children: Vec::new(),
                        })
                    }
                }
            }
        })
        .collect();

    let mut disk_bytes = 0u64;
    let mut apparent_bytes = 0u64;
    let mut item_count = 0u64;
    for c in &children {
        disk_bytes = disk_bytes.saturating_add(c.disk_bytes);
        apparent_bytes = apparent_bytes.saturating_add(c.apparent_bytes);
        item_count = item_count.saturating_add(c.item_count);
    }

    ScannedNode {
        name,
        kind: NodeKind::Directory,
        flags: 0,
        disk_bytes,
        apparent_bytes,
        item_count,
        mtime_secs: meta.mtime_secs,
        children,
    }
}

fn empty_dir(name: String, mtime_secs: i64, flags: u8) -> ScannedNode {
    ScannedNode {
        name,
        kind: NodeKind::Directory,
        flags,
        disk_bytes: 0,
        apparent_bytes: 0,
        item_count: 0,
        mtime_secs,
        children: Vec::new(),
    }
}

fn insert_scanned(tree: &mut Tree, parent: NodeId, node: ScannedNode) {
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
        insert_scanned(tree, id, child);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    #[tokio::test]
    async fn scans_temp_tree_and_dedups_hardlinks() {
        let dir = TempDir::new().unwrap();
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).unwrap();

        let f1 = sub.join("one.bin");
        let mut file = fs::File::create(&f1).unwrap();
        file.write_all(&vec![b'x'; 4096]).unwrap();
        drop(file);

        let f2 = sub.join("two_hardlink.bin");
        fs::hard_link(&f1, &f2).unwrap();

        let (tx, mut rx) = mpsc::channel(16);
        let cancel = CancellationToken::new();
        let cfg = ScanConfig {
            one_file_system: false,
            follow_symlinks: false,
            count_hardlinks: false,
            ignore_hidden: false,
            excludes: None,
            threads: Some(2),
        };

        scan_async(vec![dir.path().to_path_buf()], cfg, tx, cancel)
            .await
            .unwrap();

        let mut finished = None;
        while let Some(ev) = rx.recv().await {
            if let ScanEvent::Finished(t) = ev {
                finished = Some(t);
                break;
            }
        }
        let tree = finished.expect("expected Finished event");
        let root = tree.root.unwrap();
        assert_eq!(tree.get(root).apparent_bytes, 4096);
        assert_eq!(tree.get(root).item_count, 2);
    }
}
