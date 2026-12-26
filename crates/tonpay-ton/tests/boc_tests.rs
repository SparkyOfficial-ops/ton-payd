use tonpay_domain::{NanoAmount, TonAddress};
use tonpay_ton::{
    build_binary_comment_cell, build_internal_message, build_text_comment_cell, deserialize_boc,
    deserialize_boc_base64, parse_binary_comment_cell, parse_text_comment_cell, serialize_boc,
    serialize_boc_base64, CellBuilder,
};

#[test]
fn cell_and_boc_roundtrip_with_crc32c() {
    let mut leaf = CellBuilder::new();
    leaf.store_uint(0xdead_beef, 32).unwrap();
    leaf.store_coins(1_500_000_000).unwrap();
    let leaf_cell = leaf.build();

    let dest = TonAddress::new(0, [0x5a; 32]);
    let mut root_b = CellBuilder::new();
    root_b.store_bit(true).unwrap();
    root_b.store_address(Some(&dest)).unwrap();
    root_b.store_ref(leaf_cell.clone()).unwrap();
    let root = root_b.build();

    let boc = serialize_boc(&root, true);
    let parsed = deserialize_boc(&boc).unwrap();
    assert_eq!(parsed.hash(), root.hash());
    assert_eq!(parsed.refs().len(), 1);
    assert_eq!(parsed.refs()[0].hash(), leaf_cell.hash());

    let mut r = parsed.reader();
    assert!(r.load_bit().unwrap());
    assert_eq!(r.load_address().unwrap(), Some(dest));

    let mut lr = parsed.refs()[0].reader();
    assert_eq!(lr.load_uint(32).unwrap(), 0xdead_beef);
    assert_eq!(lr.load_coins().unwrap(), 1_500_000_000);

    // Corrupting CRC32C must fail
    let mut corrupted = boc.clone();
    *corrupted.last_mut().unwrap() ^= 0xff;
    assert!(deserialize_boc(&corrupted).is_err());
}

#[test]
fn text_and_binary_comment_roundtrip_including_snake_overflow() {
    let short = "tp_01JXYZ1234567890";
    let cell = build_text_comment_cell(short).unwrap();
    assert_eq!(parse_text_comment_cell(&cell).as_deref(), Some(short));

    // >123 bytes triggers snake cell chaining
    let long = "a".repeat(260);
    let long_cell = build_text_comment_cell(&long).unwrap();
    assert!(!long_cell.refs().is_empty());
    assert_eq!(
        parse_text_comment_cell(&long_cell).as_deref(),
        Some(long.as_str())
    );

    let bin = build_binary_comment_cell(0x1122_3344_5566_7788).unwrap();
    assert_eq!(parse_binary_comment_cell(&bin), Some(0x1122_3344_5566_7788));
}

#[test]
fn internal_message_serializes_cleanly_to_base64_boc() {
    let dest = TonAddress::new(0, [0x77; 32]);
    let body = build_text_comment_cell("invoice-42").unwrap();
    let msg = build_internal_message(false, &dest, NanoAmount::ONE_TON, Some(body), None).unwrap();
    let b64 = serialize_boc_base64(&msg);
    let back = deserialize_boc_base64(&b64).unwrap();
    assert_eq!(back.hash(), msg.hash());
}
