use shared_types::{DownloadPriority, DownloadProgress};
use std::collections::VecDeque;

pub struct DownloadScheduler {
    max_concurrent: usize,
    high: VecDeque<DownloadProgress>,
    normal: VecDeque<DownloadProgress>,
    low: VecDeque<DownloadProgress>,
}

impl Default for DownloadScheduler {
    fn default() -> Self {
        Self::new(3)
    }
}

impl DownloadScheduler {
    pub fn new(max_concurrent: usize) -> Self {
        Self {
            max_concurrent: max_concurrent.max(1),
            high: VecDeque::new(),
            normal: VecDeque::new(),
            low: VecDeque::new(),
        }
    }

    pub fn enqueue(&mut self, job: DownloadProgress) {
        if self
            .high
            .iter()
            .chain(self.normal.iter())
            .chain(self.low.iter())
            .any(|j| j.id == job.id)
        {
            return;
        }
        match job.priority {
            DownloadPriority::High => self.high.push_back(job),
            DownloadPriority::Normal => self.normal.push_back(job),
            DownloadPriority::Low => self.low.push_back(job),
        }
    }

    pub fn next_batch(&mut self, currently_active: usize) -> Vec<DownloadProgress> {
        let available = self.max_concurrent.saturating_sub(currently_active);
        let mut batch = Vec::with_capacity(available);
        for _ in 0..available {
            let next = self
                .high
                .pop_front()
                .or_else(|| self.normal.pop_front())
                .or_else(|| self.low.pop_front());
            if let Some(job) = next {
                batch.push(job);
            } else {
                break;
            }
        }
        batch
    }
}
