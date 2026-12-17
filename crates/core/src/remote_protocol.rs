use crate::protocol::PrintJobInput;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Task message the remote task service sends to the agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum RemoteTask {
    #[serde(rename = "print")]
    Print {
        request_id: String,
        #[serde(flatten)]
        job: PrintJobInput,
    },
    #[serde(rename = "print_batch")]
    PrintBatch {
        request_id: String,
        batch_id: String,
        jobs: Vec<PrintJobInput>,
    },
}

/// Error returned when a remote task response cannot be parsed.
#[derive(Debug, Error)]
pub enum RemoteProtocolError {
    #[error("invalid remote task response")]
    InvalidResponse(#[from] serde_json::Error),
}

/// Parses a remote task response; accepts a single task, an array, an empty response and null.
pub fn parse_remote_tasks(input: &str) -> Result<Vec<RemoteTask>, RemoteProtocolError> {
    if input.trim().is_empty() {
        return Ok(Vec::new());
    }

    let value: serde_json::Value = serde_json::from_str(input)?;
    if value.is_null() {
        return Ok(Vec::new());
    }

    if value.is_array() {
        let tasks: Vec<RemoteTask> =
            serde_json::from_value(value).map_err(RemoteProtocolError::InvalidResponse)?;
        return Ok(tasks);
    }

    let task = serde_json::from_value(value)?;
    Ok(vec![task])
}
