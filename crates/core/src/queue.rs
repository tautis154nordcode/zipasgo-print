use crate::protocol::PrintJobInput;
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use thiserror::Error;

/// A print task that entered the local FIFO queue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueuedJob {
    pub request_id: String,
    pub batch_id: Option<String>,
    pub job: PrintJobInput,
    #[serde(default)]
    pub remote: bool,
}

/// Queue acceptance error that maps back to a protocol error code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum QueueError {
    #[error("duplicate job id")]
    DuplicateJobId,
    #[error("duplicate batch id")]
    DuplicateBatchId,
}

/// In-memory queue state, plus duplicate protection for tasks and batches.
#[derive(Debug, Default, Clone)]
pub struct QueueState {
    pending: VecDeque<QueuedJob>,
    seen_job_ids: HashSet<String>,
    seen_batch_ids: HashSet<String>,
}

impl QueueState {
    /// Accepts a single task after checking its task ID is not a duplicate.
    pub fn accept_job(&mut self, request_id: String, job: PrintJobInput) -> Result<(), QueueError> {
        self.accept_queued_job(QueuedJob {
            request_id,
            batch_id: None,
            job,
            remote: false,
        })
    }

    /// Accepts a single task pulled from the remote service.
    pub fn accept_remote_job(
        &mut self,
        request_id: String,
        job: PrintJobInput,
    ) -> Result<(), QueueError> {
        self.accept_queued_job(QueuedJob {
            request_id,
            batch_id: None,
            job,
            remote: true,
        })
    }

    fn accept_queued_job(&mut self, queued_job: QueuedJob) -> Result<(), QueueError> {
        if self.seen_job_ids.contains(&queued_job.job.job_id) {
            return Err(QueueError::DuplicateJobId);
        }

        self.seen_job_ids.insert(queued_job.job.job_id.clone());
        self.pending.push_back(queued_job);
        Ok(())
    }

    /// Accepts a whole batch only when the batch ID and every task ID are unique.
    pub fn accept_batch(
        &mut self,
        request_id: String,
        batch_id: String,
        jobs: Vec<PrintJobInput>,
    ) -> Result<(), QueueError> {
        self.accept_batch_with_remote(request_id, batch_id, jobs, false)
    }

    /// Accepts a whole batch pulled from the remote service.
    pub fn accept_remote_batch(
        &mut self,
        request_id: String,
        batch_id: String,
        jobs: Vec<PrintJobInput>,
    ) -> Result<(), QueueError> {
        self.accept_batch_with_remote(request_id, batch_id, jobs, true)
    }

    fn accept_batch_with_remote(
        &mut self,
        request_id: String,
        batch_id: String,
        jobs: Vec<PrintJobInput>,
        remote: bool,
    ) -> Result<(), QueueError> {
        if self.seen_batch_ids.contains(&batch_id) {
            return Err(QueueError::DuplicateBatchId);
        }

        let mut batch_job_ids = HashSet::new();
        for job in &jobs {
            if self.seen_job_ids.contains(&job.job_id) || !batch_job_ids.insert(job.job_id.clone())
            {
                return Err(QueueError::DuplicateJobId);
            }
        }

        self.seen_batch_ids.insert(batch_id.clone());
        for job in jobs {
            self.seen_job_ids.insert(job.job_id.clone());
            self.pending.push_back(QueuedJob {
                request_id: request_id.clone(),
                batch_id: Some(batch_id.clone()),
                job,
                remote,
            });
        }

        Ok(())
    }

    /// Pops the next task for the worker in FIFO order.
    pub fn pop_next(&mut self) -> Option<QueuedJob> {
        self.pending.pop_front()
    }

    /// Returns a snapshot of the in-memory queue the worker has not taken yet.
    pub fn pending_jobs(&self) -> Vec<QueuedJob> {
        self.pending.iter().cloned().collect()
    }
}
