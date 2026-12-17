use std::sync::Arc;

use async_trait::async_trait;

use crate::{Command, CommandError, CommandErrorKind, CommandPolicy, CommandResult};

/// Online or offline port that runs commands.
// async-trait 0.1.89 adds #[must_use] to Future return values, which trips the duplicate attribute check of Rust 1.99.
#[allow(clippy::double_must_use)]
#[async_trait]
pub trait CommandExecutor: Send + Sync {
    async fn execute(&self, command: Command) -> Result<CommandResult, CommandError>;
}

/// Picks the online agent or the offline implementation according to the command policy.
pub struct CommandService {
    online: Option<Arc<dyn CommandExecutor>>,
    offline: Arc<dyn CommandExecutor>,
}

impl CommandService {
    /// Creates the shared command service.
    pub fn new(
        online: Option<Arc<dyn CommandExecutor>>,
        offline: Arc<dyn CommandExecutor>,
    ) -> Self {
        Self { online, offline }
    }

    /// Runs according to the command policy and falls back offline only on an explicit not-running error.
    pub async fn execute(&self, command: Command) -> Result<CommandResult, CommandError> {
        match command.policy() {
            CommandPolicy::OfflineAllowed => self.offline.execute(command).await,
            CommandPolicy::OnlineOnly => {
                let online = self.online.as_ref().ok_or_else(not_running_error)?;
                online.execute(command).await
            }
            CommandPolicy::OnlinePreferred => {
                let Some(online) = self.online.as_ref() else {
                    return self.offline.execute(command).await;
                };
                match online.execute(command.clone()).await {
                    Err(error) if error.kind == CommandErrorKind::NotRunning => {
                        self.offline.execute(command).await
                    }
                    result => result,
                }
            }
        }
    }
}

fn not_running_error() -> CommandError {
    CommandError::new(CommandErrorKind::NotRunning, "agent is not running")
}
