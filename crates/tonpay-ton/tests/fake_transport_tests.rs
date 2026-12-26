use tonpay_domain::{NanoAmount, TonAddress};
use tonpay_ton::{
    build_external_in_message, serialize_boc_base64, AccountStatus, Cell, FakeTonTransport,
    SendFault, TonError, TonTransport,
};

#[tokio::test]
async fn fake_transport_supports_fault_injection_and_balances() {
    let transport = FakeTonTransport::new(1_780_000_000);
    let wallet = TonAddress::new(0, [0x11; 32]);
    transport.set_account(
        wallet,
        NanoAmount::new(50_000_000_000),
        AccountStatus::Active,
    );

    let st = transport.get_account_state(&wallet).await.unwrap();
    assert_eq!(st.balance, NanoAmount::new(50_000_000_000));
    assert!(st.status.is_active());

    transport.push_send_fault(SendFault::RateLimited429);
    let ext = build_external_in_message(&wallet, None, Cell::empty()).unwrap();
    let boc = serialize_boc_base64(&ext);

    let err = transport.send_boc(&boc).await.unwrap_err();
    assert!(matches!(err, TonError::RateLimited { .. }));
    assert!(err.is_ambiguous_send_error());

    let ok = transport.send_boc(&boc).await.unwrap();
    assert_eq!(ok.provider, "fake-ton-transport");
    assert_eq!(transport.recorded_sends().len(), 2);
}
