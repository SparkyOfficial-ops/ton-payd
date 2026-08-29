use std::time::{Duration, Instant};

use tonpay_payout::{AdaptiveBatcher, FlushReason};

#[test]
fn adaptive_batcher_triggers_on_size_wait_and_drain() {
    let mut batcher = AdaptiveBatcher::new(10, 500);
    let t0 = Instant::now();

    assert_eq!(batcher.should_flush(0, t0), None);
    assert_eq!(batcher.should_flush(3, t0), None);
    assert_eq!(
        batcher.should_flush(3, t0 + Duration::from_millis(499)),
        None
    );
    assert_eq!(
        batcher.should_flush(3, t0 + Duration::from_millis(500)),
        Some(FlushReason::MaxWaitElapsed)
    );

    batcher.on_flushed();
    assert_eq!(
        batcher.should_flush(10, t0 + Duration::from_millis(600)),
        Some(FlushReason::MaxBatchSizeReached)
    );

    batcher.on_flushed();
    batcher.request_drain();
    assert_eq!(
        batcher.should_flush(1, t0 + Duration::from_millis(601)),
        Some(FlushReason::ForcedDrain)
    );
}
