use tonpay_domain::{NanoAmount, TonAddress};
use tonpay_ton::{
    build_internal_message, build_text_comment_cell, parse_binary_comment_cell,
    parse_text_comment_cell, CellBuilder, StateInit,
};

#[test]
fn comment_parsers_reject_wrong_opcodes_and_state_init_is_deterministic() {
    let mut b = CellBuilder::new();
    b.store_uint(0x1234_5678, 32).unwrap();
    b.store_bytes(b"not a text comment").unwrap();
    let cell = b.build();

    assert_eq!(parse_text_comment_cell(&cell), None);
    assert_eq!(parse_binary_comment_cell(&cell), None);

    // Long body forces ref storage inside internal message without overflowing cell bits
    let long_comment = build_text_comment_cell(&"x".repeat(200)).unwrap();
    let msg = build_internal_message(
        true,
        &TonAddress::new(0, [0x44; 32]),
        NanoAmount::ONE_TON,
        Some(long_comment),
        None,
    )
    .unwrap();
    assert!(!msg.refs().is_empty());

    let mut code = CellBuilder::new();
    code.store_bytes(b"code-v1").unwrap();
    let mut data = CellBuilder::new();
    data.store_uint(42, 32).unwrap();
    let si = StateInit {
        code: Some(code.build()),
        data: Some(data.build()),
    };
    let a1 = si.derive_address(0).unwrap();
    let a2 = si.derive_address(0).unwrap();
    assert_eq!(a1, a2);
    assert_eq!(a1.workchain, 0);
}
