<p align="center">
  <img src="docs/dux-logo.jpg" alt="dux logo" width="140" />
</p>

# `dux`

A fast, strictly read-only, async/parallel disk usage analyzer written in Rust.

![dux interactive TUI](docs/screenshot.jpg)

## Features

- **Strictly read-only:** Only reads directory entries and file metadata (`read_dir`, `metadata`, `symlink_metadata`, `File::open` for `--import`). Never modifies, moves, or deletes files.
- **Fast & concurrent:** Parallel filesystem traversal (`rayon`) coordinated by an async `tokio` pipeline with live progress streaming and cancellation.
- **Low memory:** Compact arena-allocated tree (`NodeId(u32)` + packed `Vec<u8>` name buffer).
- **Accurate:** Distinguishes disk block usage from apparent size (`-a`), deduplicates hardlinks by `(dev, ino)` (unless `-H`), and detects symlink cycles (`-L`).
- **Multiple modes:** Interactive `ratatui` TUI (default on TTY), non-interactive CLI tree (`--cli`), JSON / NDJSON export (`--json`, `--ndjson`), and snapshot replay (`--import`).

## Build & Install

```zsh
# Debug build
cargo build

# Release build (recommended)
cargo build --release

# Install locally into ~/.cargo/bin
cargo install --path .
```

Run tests:

```zsh
cargo test
```

## Usage

```zsh
# Interactive TUI on current directory
dux

# Interactive TUI on a specific path
dux /path/to/dir

# Non-interactive CLI tree summary
dux --cli -d 2 /path/to/dir

# JSON export & snapshot replay
dux --json /path/to/dir > snapshot.json
dux --import snapshot.json
```

### Common Options

| Flag | Description |
| :--- | :--- |
| `-c, --cli` | Force non-interactive CLI tree output |
| `-a, --apparent-size` | Show apparent file size instead of disk block usage |
| `-x, --one-file-system` | Do not cross filesystem/mount boundaries |
| `-L, --follow-symlinks` | Follow symbolic links (with cycle detection) |
| `-H, --count-hardlinks` | Count hardlinked files multiple times |
| `-d, --max-depth <N>` | Max depth to display in CLI/JSON output |
| `-n, --limit <N>` | Max entries per directory in CLI mode (default `20`) |
| `-t, --threads <N>` | Number of scanner worker threads |
| `-s, --sort <KEY>` | Sort by `size`, `apparent`, `name`, `mtime`, or `items` |
| `-r, --reverse` | Reverse sort order |
| `--exclude <GLOB>` | Exclude matching paths (repeatable) |
| `--ignore-hidden` | Skip hidden files and directories |
| `--min-size <SIZE>` | Hide entries smaller than threshold (e.g. `10M`, `1GiB`) |
| `--si` | Use base-1000 units (`KB`, `MB`, `GB`) instead of IEC (`KiB`, `MiB`) |
| `--json` / `--ndjson` | Emit tree as JSON or newline-delimited JSON |
| `--import <FILE>` | Load tree from a JSON snapshot |
| `-q, --quiet` | Suppress permission/traversal error summaries |

## TUI Keybindings

| Key | Action |
| :--- | :--- |
| `j` / `Down`, `k` / `Up` | Move cursor |
| `g` / `Home`, `G` / `End` | Jump to top / bottom |
| `PgUp` / `PgDn`, `Ctrl+u` / `Ctrl+d` | Page up / down |
| `l` / `Right` / `Enter` | Enter directory |
| `h` / `Left` / `Backspace` | Go to parent directory |
| `s` / `r` | Cycle sort key / reverse sort |
| `a` | Toggle disk vs. apparent size |
| `c` | Toggle item count column |
| `/` | Incremental name filter (`Esc` clears) |
| `Space` | Mark entry (sums marked sizes in status bar) |
| `i` | Show entry metadata modal |
| `o` / `f` | Open selected directory in Finder / file manager (or reveal file) |
| `O` | Open current directory in Finder / file manager |
| `t` | Open OS terminal at directory |
| `R` | Rescan |
| `?` | Show keyboard shortcuts modal |
| `q` / `Ctrl+c` | Quit |

## Docker

```zsh
docker build -t dux .

# Interactive TUI (read-only mount)
docker run --rm -it -v /path/to/inspect:/scan:ro dux /scan

# Non-interactive CLI summary
docker run --rm -v /path/to/inspect:/scan:ro dux --cli /scan
```

## Specification

See [SPEC.md](SPEC.md) for the full architecture, data model, and design specification.
