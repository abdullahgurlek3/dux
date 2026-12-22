# `dux` — Rust Disk Usage Analyzer Specification

## 1. Overview

`dux` is a fast, cross-platform, strictly read-only disk usage analyzer written in Rust. It combines asynchronous background processing and parallel filesystem traversal with a low-memory arena-based tree model, offering both an interactive Terminal User Interface (TUI) for exploring disk usage and a non-interactive CLI/JSON mode for scripting.

### 1.1 Goals
- **High throughput:** Saturate SSD/NVMe metadata IOPS using parallel directory traversal and minimal syscalls.
- **Accuracy:** Distinguish between allocated disk usage (blocks) and apparent size, deduplicate hardlinks, avoid symlink loops, and handle platform-specific filesystem quirks (e.g., macOS APFS firmlinks, Linux virtual filesystems).
- **Low memory footprint:** Store millions of filesystem entries in compact, cache-friendly arena structures.
- **Immediate responsiveness:** Launch the TUI immediately and process scans and rescans asynchronously in the background so user input and rendering are never blocked.
- **Strictly read-only:** Never modifies, moves, or deletes files on disk—safe to run on any filesystem or production mount.

### 1.2 Non-Goals (v1)
- File deletion, modification, or cleanup actions (read-only by design).
- Graphical desktop UI (GUI).
- Remote agent / SSH daemon protocol.
- Persistent background indexing daemon.

---

## 2. CLI Interface

### 2.1 Synopsis
```text
dux [OPTIONS] [PATH...]
```
If `PATH` is omitted, `dux` scans the current working directory (`.`). Multiple paths are aggregated under a synthetic root in the TUI or listed sequentially in CLI mode.

### 2.2 Operating Modes
- **Interactive TUI (default on TTY):** Launches the full-screen terminal explorer when stdout is a TTY and neither `--cli` nor `--json` is specified.
- **CLI Summary (`-c, --cli`):** Prints a static, human-readable tree/table summary to stdout (also automatic when stdout is not a TTY).
- **JSON Export (`--json` / `--ndjson`):** Outputs the scanned tree as structured JSON (or newline-delimited JSON) for downstream tooling.
- **Snapshot Replay (`--import <FILE>`):** Loads a previously exported JSON snapshot into the TUI or CLI without touching the filesystem.

### 2.3 Flags & Options

| Flag | Long Form | Description | Default |
| :--- | :--- | :--- | :--- |
| `-c` | `--cli` | Force non-interactive CLI output | `false` (auto if non-TTY) |
| `-a` | `--apparent-size` | Measure apparent file size (`len`) instead of disk block usage | `false` |
| `-x` | `--one-file-system` | Do not cross filesystem/mount boundaries | `false` |
| `-L` | `--follow-symlinks` | Follow symbolic links (with `(dev, ino)` cycle detection) | `false` |
| `-H` | `--count-hardlinks` | Count hardlinked files multiple times instead of deduplicating | `false` |
| `-d` | `--max-depth <N>` | Maximum depth to display in CLI/JSON output | `2` (CLI) / unlimited (JSON) |
| `-n` | `--limit <N>` | Maximum entries per directory in CLI mode | `20` |
| `-t` | `--threads <N>` | Number of scanner worker threads | Logical CPU count |
| `-s` | `--sort <KEY>` | Sort key: `size`, `apparent`, `name`, `mtime`, `items` | `size` |
| `-r` | `--reverse` | Reverse sort order | `false` |
| | `--exclude <GLOB>` | Exclude paths matching glob pattern (repeatable) | None |
| | `--ignore-hidden` | Skip hidden files/directories (leading `.` or Windows hidden attr) | `false` |
| | `--min-size <SIZE>` | Hide entries smaller than threshold (e.g., `10M`, `1GiB`) | `0` |
| | `--si` | Use base-1000 units (`KB`, `MB`, `GB`) instead of IEC (`KiB`, `MiB`) | `false` |
| | `--json` | Emit full tree as JSON | `false` |
| | `--import <FILE>` | Load tree from a JSON snapshot file | None |
| `-q` | `--quiet` | Suppress permission/traversal error summaries | `false` |

---

## 3. Interactive TUI Specification

### 3.1 Layout
1. **Header Bar:** Current directory path, total allocated/apparent size, total item count, active size mode (`Disk` vs `Apparent`), sort key, and live scan progress indicator (entries/sec, elapsed time) while scanning.
2. **Main Explorer Pane:** Scrollable list of child entries for the current directory:
   - Selection marker (`*`)
   - Size (right-aligned, color-coded by magnitude)
   - Relative percentage bar (`[████░░░░░░] 42.1%`)
   - Item count (optional column, toggleable)
   - Entry name with type indicator (`/` for directories, `@` for symlinks, `!` for unreadable/error)
3. **Footer / Status Bar:** Contextual keybinding hints, count of skipped/permission-denied entries, and summary of marked items (count + combined size).

### 3.2 Keybindings

| Key(s) | Action |
| :--- | :--- |
| `j` / `Down`, `k` / `Up` | Move cursor down / up |
| `l` / `Right` / `Enter` | Descend into selected directory |
| `h` / `Left` / `Backspace` | Ascend to parent directory |
| `g` / `Home`, `G` / `End` | Jump to top / bottom of list |
| `PgUp` / `PgDn`, `Ctrl+u` / `Ctrl+d` | Page up / page down |
| `s` | Cycle sort key (`size` -> `apparent` -> `name` -> `mtime` -> `items`) |
| `r` | Reverse sort direction |
| `a` | Toggle `Disk` (block) vs `Apparent` size display |
| `c` | Toggle item count column |
| `/` | Open incremental name filter (`Esc` clears, `Enter` confirms) |
| `Space` | Toggle mark on current entry (sums marked sizes in status bar) |
| `i` | Show detailed metadata modal (full path, inode, mtime, permissions, errors) |
| `R` | Rescan current directory |
| `o` | Reveal selected entry in OS file manager |
| `q` / `Ctrl+c` | Quit `dux` |

---

## 4. Architecture & Module Design

### 4.1 Crate & Module Structure
Single binary crate (`dux`) organized into focused internal modules (with a clean `lib.rs` boundary if library reuse is needed later):

```text
src/
├── main.rs          # Entry point, mode dispatch
├── cli.rs           # clap argument parsing & validation
├── model/
│   ├── arena.rs     # Node, NodeId, StringArena, Tree
│   └── format.rs    # Human-readable size & duration formatting
├── scanner/
│   ├── mod.rs       # Parallel traversal orchestrator
│   ├── platform.rs  # OS-specific metadata (statx/fstatat, Windows, macOS)
│   └── dedup.rs     # Hardlink & symlink-cycle tracking
├── tui/
│   ├── mod.rs       # Event loop, terminal setup/teardown
│   ├── state.rs     # Navigation, selection, filter, sort, modal state
│   └── render.rs    # ratatui widgets & layout
├── output/
│   ├── table.rs     # Non-interactive CLI tree/table printer
│   └── json.rs      # Snapshot export & import (serde)
└── error.rs         # Typed errors (thiserror)
```

### 4.2 Recommended Dependencies
- **CLI:** `clap` (v4, `derive`)
- **TUI:** `ratatui`, `crossterm`
- **Async & Concurrency:** `tokio` (async runtime, `mpsc`/`watch` channels, `spawn_blocking`), `tokio-util` (`CancellationToken`), `rayon` (parallel filesystem traversal)
- **Filesystem / OS:** `rustix` (Unix `openat`/`fstatat`/`statx`), `windows-sys` (Windows file sizes/IDs)
- **Filtering:** `globset`
- **Serialization:** `serde`, `serde_json`
- **Errors:** `thiserror`

---

## 5. Data Model & Memory Budget

To support scanning millions of files without excessive heap fragmentation, `dux` stores the tree in flat, index-based arenas.

### 5.1 `Node` Layout
Using `NodeId(u32)` (supporting up to ~4.29 billion nodes):

```rust
pub struct NodeId(u32);

pub enum NodeKind {
    File,
    Directory,
    Symlink,
    Other,
}

pub struct Node {
    pub parent: Option<NodeId>,
    pub first_child: Option<NodeId>,
    pub next_sibling: Option<NodeId>,
    pub name_offset: u32,
    pub name_len: u16,
    pub kind: NodeKind,
    pub flags: u8,            // e.g., has_error, is_mountpoint, is_marked
    pub disk_bytes: u64,
    pub apparent_bytes: u64,
    pub item_count: u64,      // 1 for files; recursive count for dirs
    pub mtime_secs: i64,
}
```

### 5.2 String Arena
Entry names (basenames only, not full paths) are packed contiguously into a `Vec<u8>` (`StringArena`), referenced by `(name_offset, name_len)`. Full paths are reconstructed on demand by walking `parent` links.

- **Target memory:** ~64–80 bytes per entry including string bytes (~64–80 MB for 1,000,000 files).

---

## 6. Scanner & Platform Correctness

### 6.1 Async Pipeline & Parallel Traversal
- **Async Orchestration (`tokio`):** The TUI event loop (`crossterm::event::EventStream`), background scans, and directory rescans (`R`) run as non-blocking async tasks coordinated via `tokio::select!`. Each background job carries a `CancellationToken` so quitting or triggering a rescan cancels in-flight work cleanly.
- **Parallel Traversal (`rayon`):** CPU- and syscall-heavy directory walking runs inside `tokio::task::spawn_blocking` backed by a `rayon` work-stealing pool. Each directory task reads entries via `openat` + `readdir` / `getdents` and stats children relative to the directory file descriptor (`fstatat`) to avoid repeated path resolution.
- **Streaming Updates:** Discovered subtrees and batched progress metrics (entries/sec, bytes scanned) are streamed to the async UI task over a bounded `tokio::sync::mpsc` channel so the TUI renders progressively without blocking input.

### 6.2 Size Calculation
- **Unix:**
  - Disk usage: `st_blocks * 512` (handles sparse files and filesystem block rounding).
  - Apparent size: `st_size`.
- **Windows:**
  - Disk usage: `GetCompressedFileSizeW` (or `FileStandardInfo` allocation size).
  - Apparent size: `nFileSizeHigh << 32 | nFileSizeLow`.

### 6.3 Hardlinks & Symlink Cycles
- **Hardlinks:** When `nlink > 1` (and `--count-hardlinks` is not set), track `(dev, ino)` in a concurrent/sharded set. Only the first encounter contributes to `disk_bytes` and `apparent_bytes`; subsequent encounters still appear in the tree with `0` counted size (or flagged as hardlink) to prevent inflating totals.
- **Symlinks:** By default, symlinks are not followed (`lstat` / `AT_SYMLINK_NOFOLLOW`). When `-L` is enabled, visited directory `(dev, ino)` pairs are tracked to break cycles.

### 6.4 Platform Quirks & Edge Cases
- **macOS APFS Firmlinks:** Avoid double-counting `/System/Volumes/Data` when scanning `/` by detecting APFS firmlinks / synthetic mount boundaries when `--one-file-system` or root scanning is active.
- **Linux Virtual Filesystems:** Automatically skip `/proc`, `/sys`, `/dev`, `/run` (or detect pseudo-fs magic numbers like `PROC_SUPER_MAGIC`, `SYSFS_MAGIC`) unless explicitly targeted as the root `PATH`.
- **Permission Errors & Vanished Files:** `EACCES`/`EPERM` increments an error counter and flags the node; `ENOENT` (concurrent deletion during scan) is silently ignored.

---

## 7. Performance Targets

- **Time-to-first-frame (TUI):** < 50 ms.
- **Scan throughput:** Within 10% of `dua` / `dust` on warm and cold caches across 500k+ file trees.
- **UI responsiveness:** Input handling and rendering remain < 16 ms per frame even while background scanning is active.

---

## 8. Testing Strategy

1. **Unit Tests:**
   - Human-readable size formatting (IEC vs SI).
   - Arena tree insertion and parent-child linking.
   - Glob exclusion matching and `--min-size` parsing.
   - Hardlink deduplication logic.
2. **Integration Tests (`tempfile`):**
   - Nested directory trees with known sizes, symlinks (including cycles), hardlinks, and sparse files.
   - Permission-denied directories (`chmod 000`) verifying graceful error reporting.
   - CLI output and `--json` / `--import` round-trip verification.
3. **TUI Tests:**
   - State-machine tests for navigation, sorting, filtering, marking, and metadata inspection using `ratatui::backend::TestBackend`.

---

## 9. Implementation Milestones

1. **Milestone 1 — Core Engine & CLI:** `Cargo.toml`, `model::arena`, `scanner` (parallel traversal + Unix/Windows metadata + hardlink dedup), `--cli` output, `--json` export.
2. **Milestone 2 — Interactive TUI:** `ratatui` explorer, live streaming scan updates, navigation, sorting, incremental filtering (`/`), and metadata modal (`i`).
3. **Milestone 3 — Snapshot Replay & Platform Polish:** `--import` snapshot replay, macOS firmlink / Linux pseudo-fs handling, and `criterion` benchmarks.

---

## 10. Git & Merge Request Policy

- **MR Size Limit:** Every Merge Request (MR) must be **at most 50 lines** (total lines added/modified/deleted in the diff).
- **Incremental Delivery:** Break milestones and features into small, focused, self-contained MRs (e.g., one small module, struct, or test slice per MR) so each change remains easy to review and verify.
