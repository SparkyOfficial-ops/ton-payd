use tonpay_webhook::{default_backoff_schedule_sec, next_retry_delay_sec};

#[test]
fn default_backoff_schedule_spans_roughly_24_hours_across_10_attempts() {
    let schedule = default_backoff_schedule_sec();
    assert_eq!(schedule.len(), 10);

    // Strictly monotonic non-decreasing
    for w in schedule.windows(2) {
        assert!(w[1] >= w[0]);
    }
    let total_sec: u64 = schedule.iter().sum();
    // ~23h52m
    assert!((80_000..=90_000).contains(&total_sec));
    assert_eq!(next_retry_delay_sec(&schedule, 1), 10);
    assert_eq!(next_retry_delay_sec(&schedule, 10), 43_200);
    assert_eq!(next_retry_delay_sec(&schedule, 99), 43_200);
}
