use tonpay_domain::{NanoAmount, TonAddress};
use tonpay_ton::{
    build_binary_comment_cell, parse_jetton_transfer_notification, CellBuilder,
    JETTON_TRANSFER_NOTIFICATION_OP, TEXT_COMMENT_OPCODE,
};

#[test]
fn jetton_notification_parses_inline_text_and_ref_binary_forward_payloads() {
    let sender = TonAddress::new(0, [0x88; 32]);

    // 1. Inline text comment forward_payload (Either::Left = 0)
    let mut inline_b = CellBuilder::new();
    inline_b
        .store_uint(u128::from(JETTON_TRANSFER_NOTIFICATION_OP), 32)
        .unwrap();
    inline_b.store_uint(11, 64).unwrap();
    inline_b.store_coins(7_500_000).unwrap();
    inline_b.store_address(Some(&sender)).unwrap();
    inline_b.store_bit(false).unwrap(); // inline
    inline_b
        .store_uint(u128::from(TEXT_COMMENT_OPCODE), 32)
        .unwrap();
    inline_b.store_bytes(b"tp_inline_memo").unwrap();

    let n1 = parse_jetton_transfer_notification(&inline_b.build())
        .unwrap()
        .unwrap();
    assert_eq!(n1.amount, NanoAmount::new(7_500_000));
    assert_eq!(n1.forward_comment.as_deref(), Some("tp_inline_memo"));

    // 2. Reference binary tag forward_payload (Either::Right = 1)
    let bin_cell = build_binary_comment_cell(0xfeed_face_cafe_0001).unwrap();
    let mut ref_b = CellBuilder::new();
    ref_b
        .store_uint(u128::from(JETTON_TRANSFER_NOTIFICATION_OP), 32)
        .unwrap();
    ref_b.store_uint(22, 64).unwrap();
    ref_b.store_coins(12_000_000).unwrap();
    ref_b.store_address(Some(&sender)).unwrap();
    ref_b.store_bit(true).unwrap(); // ref
    ref_b.store_ref(bin_cell).unwrap();

    let n2 = parse_jetton_transfer_notification(&ref_b.build())
        .unwrap()
        .unwrap();
    assert_eq!(n2.forward_binary_tag, Some(0xfeed_face_cafe_0001));
    assert_eq!(n2.forward_comment, None);

    // 3. Unrelated opcode returns Ok(None)
    let mut other = CellBuilder::new();
    other.store_uint(0xdead_beef, 32).unwrap();
    assert_eq!(
        parse_jetton_transfer_notification(&other.build()).unwrap(),
        None
    );
}
