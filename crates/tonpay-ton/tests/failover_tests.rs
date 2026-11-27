use std::sync::Arc;
use std::time::Duration;

use tonpay_domain::{NanoAmount, TonAddress};
use tonpay_ton::{
    AccountStatus, AdnlLiteClientTransport, AdnlLiteserverEndpoint, AdnlPacketFrame,
    FailoverTonTransport, FakeTonTransport, TonTransport,
};

#[test]
fn adnl_packet_frame_roundtrip_and_checksum_verification() {
    let frame = AdnlPacketFrame {
        nonce: [0x55; 32],
        payload: b"liteServer.getMasterchainInfo".to_vec(),
    };
    let encoded = frame.encode();
    let decoded = AdnlPacketFrame::decode(&encoded).unwrap();
    assert_eq!(decoded, frame);

    let mut bad = encoded;
    *bad.last_mut().unwrap() ^= 0x01;
    assert!(AdnlPacketFrame::decode(&bad).is_err());
}

#[tokio::test]
async fn failover_transport_falls_back_from_unreachable_adnl_to_healthy_provider() {
    let adnl = Arc::new(AdnlLiteClientTransport::new(AdnlLiteserverEndpoint {
        name: "adnl-primary".into(),
        host: "127.0.0.1".into(),
        port: 1, // closed port
        server_public_key_b64: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into(),
        connect_timeout_ms: 250,
    }));

    let fake = Arc::new(FakeTonTransport::new(1_780_555_000));
    let wallet = TonAddress::new(0, [0x22; 32]);
    fake.set_account(wallet, NanoAmount::ONE_TON, AccountStatus::Active);

    let failover = FailoverTonTransport::new(
        vec![
            adnl as Arc<dyn TonTransport>,
            fake as Arc<dyn TonTransport>,
        ],
        2,
        Duration::from_secs(30),
    )
    .unwrap();

    let ts = failover.get_chain_time().await.unwrap();
    assert_eq!(ts, 1_780_555_000);

    let st = failover.get_account_state(&wallet).await.unwrap();
    assert_eq!(st.balance, NanoAmount::ONE_TON);
}
