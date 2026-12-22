use std::fs;
use std::io;
use std::path::Path;
use crate::model::NodeKind;

/// Platform-normalized metadata for a single filesystem entry.
#[derive(Debug, Clone, Copy)]
pub struct EntryMeta {
    pub kind: NodeKind,
    pub disk_bytes: u64,
    pub apparent_bytes: u64,
    pub mtime_secs: i64,
    pub dev: u64,
    pub ino: u64,
    pub nlink: u64,
}

/// Read metadata for `path`, optionally following symlinks.
pub fn read_entry_meta(path: &Path, follow_symlinks: bool) -> io::Result<EntryMeta> {
    let meta = if follow_symlinks {
        fs::metadata(path)?
    } else {
        fs::symlink_metadata(path)?
    };

    let ft = meta.file_type();
    let kind = if ft.is_dir() {
        NodeKind::Directory
    } else if ft.is_symlink() {
        NodeKind::Symlink
    } else if ft.is_file() {
        NodeKind::File
    } else {
        NodeKind::Other
    };

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let apparent_bytes = meta.size();
        let disk_bytes = if kind == NodeKind::Directory {
            0
        } else {
            meta.blocks().saturating_mul(512)
        };
        Ok(EntryMeta {
            kind,
            disk_bytes,
            apparent_bytes,
            mtime_secs: meta.mtime(),
            dev: meta.dev(),
            ino: meta.ino(),
            nlink: meta.nlink(),
        })
    }

    #[cfg(not(unix))]
    {
        let apparent_bytes = if kind == NodeKind::Directory { 0 } else { meta.len() };
        let mtime_secs = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        Ok(EntryMeta {
            kind,
            disk_bytes: apparent_bytes,
            apparent_bytes,
            mtime_secs,
            dev: 0,
            ino: 0,
            nlink: 1,
        })
    }
}

/// Return true if `path` is a platform pseudo-filesystem or APFS firmlink
/// that should be skipped when traversing from a parent root.
pub fn should_skip_platform_dir(path: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        matches!(
            path.to_str(),
            Some("/proc" | "/sys" | "/dev" | "/run")
        )
    }
    #[cfg(target_os = "macos")]
    {
        matches!(
            path.to_str(),
            Some("/dev" | "/System/Volumes/Data")
        )
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = path;
        false
    }
}

/// Check if an entry should be treated as hidden.
pub fn is_hidden(name: &str) -> bool {
    name.starts_with('.') && name != "." && name != ".."
}
