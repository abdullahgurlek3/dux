use std::path::PathBuf;
use clap::{Parser, ValueEnum};

/// Sort keys supported by CLI and TUI views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Default)]
pub enum SortKey {
    #[default]
    Size,
    Apparent,
    Name,
    Mtime,
    Items,
}

impl SortKey {
    /// Cycle to the next sort key in the TUI.
    pub fn next(self) -> Self {
        match self {
            Self::Size => Self::Apparent,
            Self::Apparent => Self::Name,
            Self::Name => Self::Mtime,
            Self::Mtime => Self::Items,
            Self::Items => Self::Size,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Size => "size",
            Self::Apparent => "apparent",
            Self::Name => "name",
            Self::Mtime => "mtime",
            Self::Items => "items",
        }
    }
}

/// Fast, strictly read-only disk usage analyzer.
#[derive(Debug, Parser)]
#[command(name = "dux", version, about)]
pub struct Cli {
    /// Paths to analyze (defaults to current directory)
    #[arg(value_name = "PATH")]
    pub paths: Vec<PathBuf>,

    /// Force non-interactive CLI tree/table output
    #[arg(short = 'c', long)]
    pub cli: bool,

    /// Measure apparent file size instead of disk block usage
    #[arg(short = 'a', long)]
    pub apparent_size: bool,

    /// Do not cross filesystem/mount boundaries
    #[arg(short = 'x', long)]
    pub one_file_system: bool,

    /// Follow symbolic links (with cycle detection)
    #[arg(short = 'L', long)]
    pub follow_symlinks: bool,

    /// Count hardlinked files multiple times instead of deduplicating
    #[arg(short = 'H', long)]
    pub count_hardlinks: bool,

    /// Maximum depth to display in CLI/JSON output
    #[arg(short = 'd', long)]
    pub max_depth: Option<usize>,

    /// Maximum entries per directory in CLI mode
    #[arg(short = 'n', long, default_value_t = 20)]
    pub limit: usize,

    /// Number of scanner worker threads
    #[arg(short = 't', long)]
    pub threads: Option<usize>,

    /// Sort order
    #[arg(short = 's', long, value_enum, default_value_t = SortKey::Size)]
    pub sort: SortKey,

    /// Reverse sort order
    #[arg(short = 'r', long)]
    pub reverse: bool,

    /// Exclude paths matching glob pattern (repeatable)
    #[arg(long, value_name = "GLOB")]
    pub exclude: Vec<String>,

    /// Skip hidden files and directories
    #[arg(long)]
    pub ignore_hidden: bool,

    /// Hide entries smaller than threshold (e.g. 10M, 1GiB)
    #[arg(long, value_name = "SIZE")]
    pub min_size: Option<String>,

    /// Use base-1000 units (KB, MB, GB) instead of IEC (KiB, MiB, GiB)
    #[arg(long)]
    pub si: bool,

    /// Emit full tree as JSON
    #[arg(long)]
    pub json: bool,

    /// Emit tree as newline-delimited JSON
    #[arg(long)]
    pub ndjson: bool,

    /// Load tree from a JSON snapshot file
    #[arg(long, value_name = "FILE")]
    pub import: Option<PathBuf>,

    /// Suppress permission and traversal error summaries
    #[arg(short = 'q', long)]
    pub quiet: bool,
}
