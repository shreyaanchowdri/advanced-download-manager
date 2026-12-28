use shared_types::{DownloadPriority, DownloadProgress};
use std::collections::VecDeque;

#[derive(Default)]
pub struct DownloadScheduler {
    max_concurrent: usize,
    queue: VecDeque<DownloadProgress>,
}

impl DownloadScheduler {
    pub fn new(max_concurrent: usize) -> Self {
        Self {
            max_concurrent: max_concurrent.max(1),
            queue: VecDeque::new(),
        }
    }

    pub fn enqueue(&mut self, job: DownloadProgress) {
        // Deduplicate by job.id: don't enqueue the same download twice.
        if self.queue.iter().any(|j| j.id == job.id) {
            return;
        }
        if job.priority == DownloadPriority::High {
            self.queue.push_front(job);
        } else {
            self.queue.push_back(job);
        }
    }

    pub fn next_batch(&mut self, currently_active: usize) -> Vec<DownloadProgress> {
        let available = self.max_concurrent.saturating_sub(currently_active);
        let mut batch = Vec::with_capacity(available);
        for _ in 0..available {
            if let Some(job) = self.queue.pop_front() {
                batch.push(job);
            }
        }
        batch
    }
}
