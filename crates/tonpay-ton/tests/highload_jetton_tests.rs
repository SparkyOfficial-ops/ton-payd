use tonpay_crypto::{verify_ed25519_hash, InMemorySigner, PayoutSigner};
use tonpay_domain::{Asset, NanoAmount, QueryId23, TonAddress};
use tonpay_ton::{
    build_highload_v3_external_message, build_jetton_transfer_body, build_text_comment_cell,
    build_ton_deeplink, build_tonconnect_payload, derive_highload_v3_address,
    deserialize_boc_base64, parse_jetton_transfer_notification, render_qr_svg, CellBuilder,
    HighloadV3Config, JettonTransferParams, OutActionSendMsg, DEFAULT_JETTON_FORWARD_TON,
    JETTON_TRANSFER_NOTIFICATION_OP, JETTON_TRANSFER_OP,
};

#[tokio::test]
async fn highload_v3_builds_valid_signed_external_boc_for_254_actions() {
    let signer = InMemorySigner::generate();
    let pk = signer.public_key().await.unwrap();
    let wallet = derive_highload_v3_address(&pk, 0x10ad, 300, 0).unwrap();
    let cfg = HighloadV3Config::new(wallet);

    let mut actions = Vec::new();
    for i in 0..254u8 {
        let dest = TonAddress::new(0, [i; 32]);
        let comment = build_text_comment_cell(&format!("payout-{i}")).unwrap();
        actions.push(
            OutActionSendMsg::simple_transfer(
                &dest,
                NanoAmount::new(100_000_000),
                false,
                Some(comment),
                None,
            )
            .unwrap(),
        );
    }

    let qid = QueryId23::new(12, 345).unwrap();
    let signed = build_highload_v3_external_message(&cfg, &signer, qid, 1_780_000_000, &actions)
        .await
        .unwrap();
    assert_eq!(signed.action_count, 254);
    assert_eq!(signed.recursion_depth, 0);

    // Verify BoC parses cleanly and Ed25519 signature validates against inner signing_cell hash
    let root = deserialize_boc_base64(&signed.boc_base64).unwrap();
    let ext_body = root.refs().last().unwrap();
    let mut br = ext_body.reader();
    let sig_vec = br.load_bytes(64).unwrap();
    let mut sig = [0u8; 64];
    sig.copy_from_slice(&sig_vec);
    let signing_cell = &ext_body.refs()[0];
    verify_ed25519_hash(&pk, &signing_cell.hash(), &sig).unwrap();
}

#[test]
fn tep74_transfer_and_notification_codec_roundtrip() {
    let dest = TonAddress::new(0, [0x22; 32]);
    let resp = TonAddress::new(0, [0x33; 32]);
    let body = build_jetton_transfer_body(&JettonTransferParams {
        query_id: 99,
        amount: NanoAmount::new(25_000_000),
        destination: dest,
        response_destination: resp,
        forward_ton_amount: DEFAULT_JETTON_FORWARD_TON,
        forward_comment: Some("tp_01JXYZ".into()),
    })
    .unwrap();

    let mut r = body.reader();
    assert_eq!(r.load_uint(32).unwrap() as u32, JETTON_TRANSFER_OP);
    assert_eq!(r.load_uint(64).unwrap() as u64, 99);
    assert_eq!(r.load_coins().unwrap(), 25_000_000);
    assert_eq!(r.load_address().unwrap(), Some(dest));

    // Build a transfer_notification cell and verify parser extracts sender, amount, and comment
    let sender = TonAddress::new(0, [0x99; 32]);
    let comment_cell = build_text_comment_cell("tp_01INVOICE").unwrap();
    let mut nb = CellBuilder::new();
    nb.store_uint(u128::from(JETTON_TRANSFER_NOTIFICATION_OP), 32)
        .unwrap();
    nb.store_uint(777, 64).unwrap();
    nb.store_coins(50_000_000).unwrap();
    nb.store_address(Some(&sender)).unwrap();
    nb.store_bit(true).unwrap();
    nb.store_ref(comment_cell).unwrap();
    let notif = parse_jetton_transfer_notification(&nb.build())
        .unwrap()
        .unwrap();
    assert_eq!(notif.query_id, 777);
    assert_eq!(notif.amount, NanoAmount::new(50_000_000));
    assert_eq!(notif.sender, sender);
    assert_eq!(notif.forward_comment.as_deref(), Some("tp_01INVOICE"));
}

#[test]
fn deeplink_tonconnect_and_qr_svg_generate_cleanly() {
    let merchant = TonAddress::new(0, [0xab; 32]);
    let link = build_ton_deeplink(&merchant, &Asset::Ton, NanoAmount::ONE_TON, "tp_01ABC");
    assert!(link.starts_with("ton://transfer/UQ"));
    assert!(link.contains("amount=1000000000"));
    assert!(link.contains("text=tp_01ABC"));

    let payload = build_tonconnect_payload(
        &merchant,
        &Asset::Ton,
        NanoAmount::ONE_TON,
        "tp_01ABC",
        1_780_001_000,
    )
    .unwrap();
    assert_eq!(payload["validUntil"], 1_780_001_000);

    let svg = render_qr_svg(&link).unwrap();
    assert!(svg.contains("<svg"));
    assert!(svg.contains("</svg>"));
}
