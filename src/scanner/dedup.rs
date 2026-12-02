use std::collections::HashSet;
use std::sync::Mutex;

const SHARDS: usize = 64;

/// Sharded concurrent `(dev, ino)` set for hardlink deduplication and symlink cycle detection.
pub struct InodeTracker {
    shards: Vec<Mutex<HashSet<(u64, u64)>>>,
}

impl Default for InodeTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl InodeTracker {
    pub fn new() -> Self {
        let mut shards = Vec::with_capacity(SHARDS);
        for _ in 0..SHARDS {
            shards.push(Mutex::new(HashSet::new()));
        }
        Self { shards }
    }

    /// Insert `(dev, ino)`. Returns `true` if newly inserted, `false` if already seen.
    pub fn mark_seen(&self, dev: u64, ino: u64) -> bool {
        if dev == 0 && ino == 0 {
            return true;
        }
        let idx = ((dev ^ ino.rotate_left(17)) as usize) & (SHARDS - 1);
        let mut guard = self.shards[idx].lock().expect("inode shard poisoned");
        guard.insert((dev, ino))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_duplicates() {
        let tracker = InodeTracker::new();
        assert!(tracker.mark_seen(1, 42));
        assert!(!tracker.mark_seen(1, 42));
        assert!(tracker.mark_seen(1, 43));
    }
}
