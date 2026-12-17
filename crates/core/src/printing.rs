use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

/// Printer summary returned by a platform backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrinterInfo {
    pub name: String,
    pub is_default: bool,
    pub dpi: Option<u32>,
    pub port: Option<String>,
    pub is_local: Option<bool>,
    pub is_network: Option<bool>,
    pub is_virtual: Option<bool>,
}

impl PrinterInfo {
    /// Builds a summary with only the name and default flag; unknown platform fields stay empty.
    pub fn new(name: String, is_default: bool) -> Self {
        Self {
            name,
            is_default,
            dpi: None,
            port: None,
            is_local: None,
            is_network: None,
            is_virtual: None,
        }
    }
}

/// Paper size a printer supports, or a custom fallback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaperInfo {
    pub id: String,
    pub name: String,
    pub width_mm: f64,
    pub height_mm: f64,
}

/// Printer tray or paper source option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrinterTrayInfo {
    pub id: String,
    pub name: String,
}

/// Printer media type option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrinterMediaTypeInfo {
    pub id: String,
    pub name: String,
}

/// How a PDF page is sized when it differs from the paper.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PrintScaling {
    /// Fills the printable area, so pages are enlarged as well.
    #[default]
    Fit,
    /// Original size. Resizing a barcode even by 1% can make it unreadable.
    Noscale,
    /// Original size, unless the page is larger than the paper.
    Shrink,
}

/// Options a backend needs to submit one PDF print job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrintOptions {
    pub printer_name: String,
    pub paper: PaperInfo,
    pub copies: u16,
    pub scaling: PrintScaling,
    /// Pages to print, such as `1-6,8`; all when empty.
    pub pages: Option<String>,
}

/// Options a backend needs to submit one raw print job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawPrintOptions {
    pub printer_name: String,
}

/// Trackable details after a platform print command was submitted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintSubmission {
    pub submitted_at: String,
    pub backend: String,
    pub system_job_id: Option<String>,
    pub tracking_supported: bool,
}

/// Conservative result of platform queue tracking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrintTrackingOutcome {
    Completed { message: String },
    Failed { message: String },
    Unknown { message: String },
}

/// Error returned by a platform print backend.
#[derive(Debug, Error)]
pub enum PrintError {
    #[error("printer not found: {0}")]
    PrinterNotFound(String),
    #[error("paper not found: {0}")]
    PaperNotFound(String),
    #[error("print command failed: {command}: {message}")]
    CommandFailed { command: String, message: String },
    #[error("printing is not supported on this platform")]
    UnsupportedPlatform,
}

/// Common result type of the platform print backends.
pub type PrintResult<T> = Result<T, PrintError>;

/// Platform print abstraction used by the queue worker and feature entry points.
pub trait PrintBackend {
    /// Lists the installed printers.
    fn list_printers(&self) -> PrintResult<Vec<PrinterInfo>>;
    /// Lists the papers of a printer.
    fn list_papers(&self, printer_name: &str) -> PrintResult<Vec<PaperInfo>>;
    /// Returns the paper the printer is set to; nothing when the platform cannot tell.
    fn current_paper(&self, _printer_name: &str) -> PrintResult<Option<PaperInfo>> {
        Ok(None)
    }
    /// Lists the trays of a printer; returns an empty list when the platform cannot enumerate them.
    fn list_trays(&self, _printer_name: &str) -> PrintResult<Vec<PrinterTrayInfo>> {
        Ok(Vec::new())
    }
    /// Lists the media types of a printer; returns an empty list when the platform cannot enumerate them.
    fn list_media_types(&self, _printer_name: &str) -> PrintResult<Vec<PrinterMediaTypeInfo>> {
        Ok(Vec::new())
    }
    /// Sends a PDF file to the platform print queue.
    fn print_pdf(&self, path: &Path, options: &PrintOptions) -> PrintResult<PrintSubmission>;
    /// Sends raw printer command bytes to the platform print queue.
    fn print_raw(&self, data: &[u8], options: &RawPrintOptions) -> PrintResult<PrintSubmission>;
    /// Queries the platform queue for a conservative status of this submission.
    fn track_submission(
        &self,
        _submission: &PrintSubmission,
        _options: &PrintOptions,
    ) -> PrintTrackingOutcome {
        PrintTrackingOutcome::Unknown {
            message: "platform does not provide trackable print status".to_string(),
        }
    }
    /// Queries the platform queue for a conservative status of a raw submission.
    fn track_raw_submission(
        &self,
        _submission: &PrintSubmission,
        _options: &RawPrintOptions,
    ) -> PrintTrackingOutcome {
        PrintTrackingOutcome::Unknown {
            message: "platform does not provide trackable raw print status".to_string(),
        }
    }
}
