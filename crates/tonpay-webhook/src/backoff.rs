use chrono::{DateTime, Duration, Utc};

/// Computes the next retry delay in seconds for 1-indexed failure `attempt`.
pub fn next_retry_delay_sec(schedule: &[u64], attempt: u32) -> u64 {
    if schedule.is_empty() {
        // Fallback exponential backoff: 10 * 2^(attempt-1), capped at 12 hours
        let exp = attempt.saturating_sub(1).min(12);
        return (10u64.saturating_mul(1u64 << exp)).min(43_200);
    }
    let idx = (attempt.saturating_sub(1) as usize).min(schedule.len() - 1);
    schedule[idx]
}

pub fn compute_next_retry_at(now: DateTime<Utc>, schedule: &[u64], attempt: u32) -> DateTime<Utc> {
    let delay = next_retry_delay_sec(schedule, attempt);
    now + Duration::seconds(delay as i64)
}
