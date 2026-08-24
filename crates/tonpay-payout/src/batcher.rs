use std::time::{Duration, Instant};

/// Reason why the `AdaptiveBatcher` decided to flush queued payouts into a Highload v3 batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlushReason {
    MaxBatchSizeReached,
    MaxWaitElapsed,
    ForcedDrain,
}

/// Adaptive batching controller deciding when to seal queued payouts into a single Highload v3 tx.
#[derive(Debug, Clone)]
pub struct AdaptiveBatcher {
    max_batch_size: usize,
    max_wait: Duration,
    first_seen_pending: Option<Instant>,
    drain_requested: bool,
}

impl AdaptiveBatcher {
    pub fn new(max_batch_size: usize, max_wait_ms: u64) -> Self {
        Self {
            max_batch_size: max_batch_size.max(1),
            max_wait: Duration::from_millis(max_wait_ms),
            first_seen_pending: None,
            drain_requested: false,
        }
    }

    pub fn max_batch_size(&self) -> usize {
        self.max_batch_size
    }

    /// Marks that an operator or graceful shutdown requested immediate draining.
    pub fn request_drain(&mut self) {
        self.drain_requested = true;
    }

    pub fn clear_drain(&mut self) {
        self.drain_requested = false;
    }

    pub fn is_draining(&self) -> bool {
        self.drain_requested
    }

    /// Evaluates whether the current `queued_count` should be flushed right now.
    pub fn should_flush(&mut self, queued_count: usize, now: Instant) -> Option<FlushReason> {
        if queued_count == 0 {
            self.first_seen_pending = None;
            return None;
        }
        if self.drain_requested {
            return Some(FlushReason::ForcedDrain);
        }
        if queued_count >= self.max_batch_size {
            return Some(FlushReason::MaxBatchSizeReached);
        }
        let started = *self.first_seen_pending.get_or_insert(now);
        if now.saturating_duration_since(started) >= self.max_wait {
            return Some(FlushReason::MaxWaitElapsed);
        }
        None
    }

    /// Resets the pending timer after a batch flush occurs.
    pub fn on_flushed(&mut self) {
        self.first_seen_pending = None;
    }
}
