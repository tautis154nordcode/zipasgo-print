use crate::{
    config::{AgentConfig, MIN_REMOTE_MAX_REPORT_RETRIES, MIN_REMOTE_POLL_INTERVAL_SECONDS},
    ip_whitelist::validate_allowed_ip_entry,
    logs::LogStore,
    logs::TaskLogEntry,
    printing::{default_backend, PrintBackend},
    protocol::validate_origin,
    queue::QueueState,
    remote_store::RemoteStore,
    task_history::TaskHistoryStore,
};
use std::{io, path::PathBuf, sync::Arc};
use tokio::sync::{broadcast, Mutex, Notify, RwLock};

const STATUS_EVENT_CAPACITY: usize = 128;

/// Runtime state shared by Tauri commands, HTTP routes and workers.
#[derive(Clone)]
pub struct AgentState {
    pub config: Arc<RwLock<AgentConfig>>,
    pub config_path: Option<PathBuf>,
    pub logs: Arc<Mutex<LogStore>>,
    pub status_events: broadcast::Sender<TaskLogEntry>,
    pub queue: Arc<Mutex<QueueState>>,
    pub queue_notify: Arc<Notify>,
    pub remote_notify: Arc<Notify>,
    pub print_lock: Arc<Mutex<()>>,
    pub printing: Arc<dyn PrintBackend + Send + Sync>,
    pub remote_store: Option<Arc<RemoteStore>>,
    pub task_history: Option<Arc<TaskHistoryStore>>,
}

impl AgentState {
    /// Creates the app state with the platform's default print backend.
    pub fn new(config: AgentConfig) -> Self {
        Self::with_printing(config, default_backend())
    }

    /// Creates an app state that persists the configuration at the given path.
    pub fn with_config_path(config: AgentConfig, config_path: PathBuf) -> Self {
        Self::with_config_path_and_printing(config, config_path, default_backend())
    }

    /// Creates a persistent app state with an injected print backend.
    pub fn with_config_path_and_printing(
        config: AgentConfig,
        config_path: PathBuf,
        printing: Box<dyn PrintBackend + Send + Sync>,
    ) -> Self {
        Self::with_printing_and_config_path(config, printing, Some(config_path))
    }

    /// Creates an app state with an injected print backend and no configuration file.
    pub fn with_printing(
        config: AgentConfig,
        printing: Box<dyn PrintBackend + Send + Sync>,
    ) -> Self {
        Self::with_printing_and_config_path(config, printing, None)
    }

    /// Builds the state container shared by all public constructors.
    fn with_printing_and_config_path(
        config: AgentConfig,
        printing: Box<dyn PrintBackend + Send + Sync>,
        config_path: Option<PathBuf>,
    ) -> Self {
        let (status_events, _) = broadcast::channel(STATUS_EVENT_CAPACITY);
        Self {
            config: Arc::new(RwLock::new(config.normalized())),
            config_path,
            logs: Arc::new(Mutex::new(LogStore::default())),
            status_events,
            queue: Arc::new(Mutex::new(QueueState::default())),
            queue_notify: Arc::new(Notify::new()),
            remote_notify: Arc::new(Notify::new()),
            print_lock: Arc::new(Mutex::new(())),
            printing: Arc::from(printing),
            remote_store: None,
            task_history: None,
        }
    }

    /// Injects the remote task SQLite store, for production start-up and related tests.
    pub fn with_remote_store(mut self, remote_store: RemoteStore) -> Self {
        self.remote_store = Some(Arc::new(remote_store));
        self
    }

    /// Injects the task history SQLite store, for production start-up and related tests.
    pub fn with_task_history_store(mut self, task_history: TaskHistoryStore) -> Self {
        self.task_history = Some(Arc::new(task_history));
        self
    }

    /// Validates, persists when needed and applies a new configuration.
    pub async fn save_config(&self, config: AgentConfig) -> Result<AgentConfig, io::Error> {
        for origin in &config.security.allowed_origins {
            validate_origin(origin)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        }
        for entry in &config.security.allowed_ips {
            validate_allowed_ip_entry(entry)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        }
        let config = config.normalized();
        if config.remote.poll_interval_seconds < MIN_REMOTE_POLL_INTERVAL_SECONDS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "Poll interval must be at least {MIN_REMOTE_POLL_INTERVAL_SECONDS} seconds"
                ),
            ));
        }
        if config.remote.max_report_retries < MIN_REMOTE_MAX_REPORT_RETRIES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("Report retries must be at least {MIN_REMOTE_MAX_REPORT_RETRIES}"),
            ));
        }

        if let Some(path) = &self.config_path {
            config.save(path)?;
        }

        *self.config.write().await = config.clone();
        self.remote_notify.notify_waiters();
        Ok(config)
    }

    /// Subscribes one WebSocket connection to worker status events.
    pub fn subscribe_status_events(&self) -> broadcast::Receiver<TaskLogEntry> {
        self.status_events.subscribe()
    }

    /// Broadcasts a status event to active subscribers.
    pub fn broadcast_status(&self, entry: TaskLogEntry) {
        let _ = self.status_events.send(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AgentConfig, MIN_REMOTE_POLL_INTERVAL_SECONDS};

    #[tokio::test]
    async fn save_config_rejects_remote_poll_interval_below_minimum() {
        let state = AgentState::new(AgentConfig::default());
        let mut config = AgentConfig::default();
        config.remote.poll_interval_seconds = MIN_REMOTE_POLL_INTERVAL_SECONDS - 1;

        let error = state.save_config(config).await.unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[tokio::test]
    async fn save_config_rejects_invalid_allowed_ips() {
        let state = AgentState::new(AgentConfig::default());
        let mut config = AgentConfig::default();
        config.security.allowed_ips = vec!["127.0.0.1".to_string(), "0.0.0.0".to_string()];

        let error = state.save_config(config).await.unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
}
