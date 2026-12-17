use async_trait::async_trait;

use crate::{CommandError, CommandErrorKind, ProductKind};

/// Desktop integration capabilities implemented by each product.
// async-trait 0.1.89 adds #[must_use] to Future return values, which trips the duplicate attribute check of Rust 1.99.
#[allow(clippy::double_must_use)]
#[async_trait]
pub trait ProductCommandAdapter: Send + Sync {
    /// Returns the product type of the current executable.
    fn product_kind(&self) -> ProductKind {
        ProductKind::Desktop
    }
    /// Returns whether start at login is enabled.
    async fn autostart_status(&self) -> Result<bool, CommandError>;

    /// Enables or disables start at login.
    async fn set_autostart(&self, enabled: bool) -> Result<(), CommandError>;

    /// Sets the desktop app language.
    async fn set_language(&self, language: &str) -> Result<(), CommandError>;
}

/// Returns a stable error for products without desktop integration.
pub struct UnsupportedProductCommandAdapter {
    reason: &'static str,
    kind: ProductKind,
}

impl UnsupportedProductCommandAdapter {
    /// Creates an adapter for unsupported product capabilities.
    pub fn new(reason: &'static str) -> Self {
        Self {
            reason,
            kind: ProductKind::Desktop,
        }
    }

    /// Creates the unsupported adapter of the headless product.
    pub fn headless(reason: &'static str) -> Self {
        Self {
            reason,
            kind: ProductKind::Headless,
        }
    }

    fn error(&self) -> CommandError {
        CommandError::new(CommandErrorKind::Unsupported, self.reason)
    }
}

#[async_trait]
impl ProductCommandAdapter for UnsupportedProductCommandAdapter {
    fn product_kind(&self) -> ProductKind {
        self.kind
    }
    async fn autostart_status(&self) -> Result<bool, CommandError> {
        Err(self.error())
    }

    async fn set_autostart(&self, _enabled: bool) -> Result<(), CommandError> {
        Err(self.error())
    }

    async fn set_language(&self, _language: &str) -> Result<(), CommandError> {
        Err(self.error())
    }
}
