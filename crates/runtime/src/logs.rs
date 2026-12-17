use std::collections::VecDeque;

pub use print_bridge_core::activity::TaskLogEntry;

/// Default number of in-memory task log entries kept.
pub const DEFAULT_LOG_CAPACITY: usize = 500;

/// Fixed-capacity in-memory log store that keeps only the latest task records.
#[derive(Debug, Clone)]
pub struct LogStore {
    capacity: usize,
    entries: VecDeque<TaskLogEntry>,
}

impl Default for LogStore {
    /// Creates the log store with the default capacity.
    fn default() -> Self {
        Self::with_capacity(DEFAULT_LOG_CAPACITY)
    }
}

impl LogStore {
    /// Creates the log store with the given maximum number of entries.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity,
            entries: VecDeque::new(),
        }
    }

    /// Adds a log entry and drops the oldest one when over capacity.
    pub fn push(&mut self, entry: TaskLogEntry) {
        self.entries.push_back(entry);

        while self.entries.len() > self.capacity {
            self.entries.pop_front();
        }
    }

    /// Returns the log entries from oldest to newest.
    pub fn recent(&self) -> Vec<TaskLogEntry> {
        self.entries.iter().cloned().collect()
    }

    /// Clears the in-memory log entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}
