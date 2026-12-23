use tonpay_domain::{DomainError, TonAddress};

#[test]
fn ton_address_supports_testnet_tags_and_rejects_malformed_inputs() {
    let addr = TonAddress::new(0, [0x3c; 32]);
    let tn_bounce = addr.to_user_friendly(true, true);
    let tn_nonbounce = addr.to_user_friendly(false, true);

    assert!(tn_bounce.starts_with("kQ"));
    assert!(tn_nonbounce.starts_with("0Q"));
    assert_eq!(TonAddress::parse(&tn_bounce).unwrap(), addr);
    assert_eq!(TonAddress::parse(&tn_nonbounce).unwrap(), addr);

    // Unpadded base64url (strip any trailing '=')
    let unpadded = tn_bounce.trim_end_matches('=');
    assert_eq!(TonAddress::parse(unpadded).unwrap(), addr);

    // Reject empty, bad workchain, bad hex length, invalid tag
    assert!(matches!(
        TonAddress::parse(""),
        Err(DomainError::InvalidAddress(_))
    ));
    assert!(matches!(
        TonAddress::parse("5:0000000000000000000000000000000000000000000000000000000000000000"),
        Err(DomainError::InvalidAddress(_))
    ));
    assert!(matches!(
        TonAddress::parse("0:abcd"),
        Err(DomainError::InvalidAddress(_))
    ));
    assert!(matches!(
        TonAddress::parse("not-an-address"),
        Err(DomainError::InvalidAddress(_))
    ));
}
