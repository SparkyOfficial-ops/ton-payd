use tonpay_crypto::{verify_ed25519_hash, InMemorySigner, PayoutSigner};
use tonpay_domain::{NanoAmount, QueryId23, TonAddress};
use tonpay_ton::{
    build_highload_v3_recursive_external_message, derive_highload_v3_address,
    deserialize_boc_base64, estimate_recursive_self_call_ton, recursive_depth_for_actions,
    HighloadV3Config, OutActionSendMsg,
};

fn make_actions(count: usize) -> Vec<OutActionSendMsg> {
    (0..count)
        .map(|i| {
            let mut hash = [0u8; 32];
            hash[0..8].copy_from_slice(&(i as u64).to_be_bytes());
            let dest = TonAddress::new(0, hash);
            OutActionSendMsg::simple_transfer(&dest, NanoAmount::new(10_000_000), false, None, None)
                .unwrap()
        })
        .collect()
}

#[tokio::test]
async fn recursive_highload_v3_packs_255_510_and_1000_transfers_in_single_external_boc() {
    assert_eq!(recursive_depth_for_actions(254), 0);
    assert_eq!(recursive_depth_for_actions(255), 1);
    assert_eq!(recursive_depth_for_actions(507), 1);
    assert_eq!(recursive_depth_for_actions(508), 2);
    assert_eq!(recursive_depth_for_actions(1000), 3);

    let signer = InMemorySigner::generate();
    let pk = signer.public_key().await.unwrap();
    let wallet = derive_highload_v3_address(&pk, 0x10ad, 300, 0).unwrap();
    let cfg = HighloadV3Config::new(wallet);

    for (count, expected_depth) in [(254usize, 0u32), (255, 1), (510, 2), (1000, 3)] {
        let actions = make_actions(count);
        let qid = QueryId23::new(1, count as u16).unwrap();
        let signed = build_highload_v3_recursive_external_message(
            &cfg,
            &signer,
            qid,
            1_780_000_000,
            &actions,
        )
        .await
        .unwrap();

        assert_eq!(signed.action_count, count);
        assert_eq!(signed.recursion_depth, expected_depth);

        // Verify full BoC roundtrip and valid Ed25519 signature over signing cell hash
        let root = deserialize_boc_base64(&signed.boc_base64).unwrap();
        let ext_body = root.refs().last().unwrap();
        let mut br = ext_body.reader();
        let sig_vec = br.load_bytes(64).unwrap();
        let mut sig = [0u8; 64];
        sig.copy_from_slice(&sig_vec);
        let signing_cell = &ext_body.refs()[0];
        verify_ed25519_hash(&pk, &signing_cell.hash(), &sig).unwrap();

        let gas = estimate_recursive_self_call_ton(count).unwrap();
        assert!(gas.as_u128() >= 10_000_000);
    }
}
