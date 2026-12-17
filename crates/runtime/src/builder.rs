use crate::{
    config::AgentConfig,
    printing::{self, PrintBackend},
    remote_store::RemoteStore,
    state::AgentState,
    task_history::TaskHistoryStore,
    AgentRuntime, RuntimeError,
};
use std::path::PathBuf;

/// Locations of the agent configuration, persisted data and runtime files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimePaths {
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub runtime_dir: PathBuf,
}

impl RuntimePaths {
    /// Builds the path set from the configuration file and data directory.
    pub fn new(config_path: PathBuf, data_dir: PathBuf, runtime_dir: PathBuf) -> Self {
        Self {
            config_path,
            data_dir,
            runtime_dir,
        }
    }

    /// Returns the remote task database path.
    pub fn remote_store_path(&self) -> PathBuf {
        self.data_dir.join("remote.sqlite3")
    }

    /// Returns the task history database path.
    pub fn task_history_path(&self) -> PathBuf {
        self.data_dir.join("task_history.sqlite3")
    }
}

/// Assembles the platform implementations and persistence paths the agent runtime needs.
pub struct RuntimeBuilder {
    paths: RuntimePaths,
    printing: Option<Box<dyn PrintBackend + Send + Sync>>,
}

impl RuntimeBuilder {
    /// Starts assembling with explicit configuration, data and runtime directories.
    pub fn new(paths: RuntimePaths) -> Self {
        Self {
            paths,
            printing: None,
        }
    }

    /// Injects the platform print backend chosen by the current product.
    pub fn print_backend(mut self, printing: Box<dyn PrintBackend + Send + Sync>) -> Self {
        self.printing = Some(printing);
        self
    }

    /// Creates directories, loads the configuration and opens the persistent stores.
    pub fn build(self) -> Result<AgentRuntime, RuntimeError> {
        std::fs::create_dir_all(&self.paths.data_dir)?;
        std::fs::create_dir_all(&self.paths.runtime_dir)?;
        if let Some(parent) = self.paths.config_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let config = AgentConfig::load(&self.paths.config_path)?;
        let remote_store = RemoteStore::open(&self.paths.remote_store_path())?;
        let task_history = TaskHistoryStore::open(&self.paths.task_history_path())?;
        let printing = self.printing.unwrap_or_else(printing::default_backend);
        let state = AgentState::with_config_path_and_printing(
            config,
            self.paths.config_path.clone(),
            printing,
        )
        .with_remote_store(remote_store)
        .with_task_history_store(task_history);

        Ok(AgentRuntime::new(self.paths, state))
    }
}
