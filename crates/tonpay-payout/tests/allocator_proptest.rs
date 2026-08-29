use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use proptest::prelude::*;
use tonpay_domain::{QueryId23, TonAddress};
use tonpay_payout::QueryIdAllocator;
use tonpay_store::SqliteStore;

proptest! {
    #[test]
    fn query_id_23_bit_1023_is_never_valid_and_linear_index_is_bijective(
        idx in 0u32..QueryId23::TOTAL_USABLE_SLOTS
    ) {
        let qid = QueryId23::from_linear_index(idx).unwrap();
        prop_assert!(qid.shift() <= QueryId23::MAX_SHIFT);
        prop_assert!(qid.bit_number() <= QueryId23::MAX_BIT_NUMBER);
        prop_assert_ne!(qid.bit_number(), 1023);
        prop_assert_eq!(qid.to_linear_index(), idx);
        prop_assert_eq!(QueryId23::from_raw(qid.to_raw()).unwrap(), qid);
    }

    #[test]
    fn allocator_never_reuses_slot_before_cooldown_deadline(
        ops in prop::collection::vec((0u8..3, 0i64..400), 1..40)
    ) {
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async {
            let store = Arc::new(SqliteStore::in_memory().await.unwrap());
            let wallet = TonAddress::new(0, [0x77; 32]);
            let timeout = 300u32;
            let margin = 60u32;
            let alloc = QueryIdAllocator::new(store, wallet, timeout, margin);

            let mut now = 1_780_000_000i64;
            let mut active: Vec<QueryId23> = Vec::new();
            let mut cooldown_until: HashMap<u32, i64> = HashMap::new();
            let mut active_set: HashSet<u32> = HashSet::new();

            for (idx, (op, dt)) in ops.into_iter().enumerate() {
                now += dt;
                match op {
                    0 | 1 => {
                        let qid = alloc.allocate(&format!("b_{idx}"), now).await.unwrap();
                        assert_ne!(qid.bit_number(), 1023);
                        assert!(
                            !active_set.contains(&qid.to_raw()),
                            "allocated already-active query_id {}",
                            qid
                        );
                        if let Some(&deadline) = cooldown_until.get(&qid.to_raw()) {
                            assert!(
                                now >= deadline,
                                "reused slot {} at t={now} before cooldown deadline={deadline}",
                                qid
                            );
                        }
                        active_set.insert(qid.to_raw());
                        active.push(qid);
                    }
                    _ => {
                        if let Some(qid) = active.pop() {
                            active_set.remove(&qid.to_raw());
                            alloc.release(qid, now).await.unwrap();
                            cooldown_until.insert(qid.to_raw(), alloc.available_after(now));
                        }
                    }
                }
            }
        });
    }
}
