use serde_json::json;
use tonpay_domain::{NanoAmount, QueryId23, TonAddress};
use tonpay_ton::{
    build_external_in_message, serialize_boc_base64, Cell, TonTransport, ToncenterEndpointConfig,
    ToncenterPool,
};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn toncenter_pool_fails_over_on_429_rate_limit() {
    let primary = MockServer::start().await;
    let backup = MockServer::start().await;

    Mock::given(method("POST"))
        .and(path("/sendBocReturnHash"))
        .respond_with(ResponseTemplate::new(429).set_body_string("rate limit exceeded"))
        .mount(&primary)
        .await;

    Mock::given(method("POST"))
        .and(path("/sendBocReturnHash"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true,
            "result": { "hash": "abcdef123456" }
        })))
        .mount(&backup)
        .await;

    let pool = ToncenterPool::from_configs(vec![
        ToncenterEndpointConfig {
            name: "primary".into(),
            base_url: primary.uri(),
            api_key: None,
            max_rps: 50,
            timeout_ms: 2000,
        },
        ToncenterEndpointConfig {
            name: "backup".into(),
            base_url: backup.uri(),
            api_key: None,
            max_rps: 50,
            timeout_ms: 2000,
        },
    ])
    .unwrap();

    let wallet = TonAddress::new(0, [0x44; 32]);
    let boc =
        serialize_boc_base64(&build_external_in_message(&wallet, None, Cell::empty()).unwrap());
    let res = pool.send_boc(&boc).await.unwrap();
    assert_eq!(res.provider, "backup");
    assert_eq!(res.boc_hash, "abcdef123456");
}

#[tokio::test]
async fn toncenter_client_parses_account_info_and_is_processed() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/getAddressInformation"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true,
            "result": {
                "balance": "15000000000",
                "state": "active",
                "last_transaction_id": { "lt": "42000001", "hash": "txhash01" }
            }
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/runGetMethod"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true,
            "result": {
                "exit_code": 0,
                "stack": [["num", "-0x1"]]
            }
        })))
        .mount(&server)
        .await;

    let pool = ToncenterPool::from_configs(vec![ToncenterEndpointConfig {
        name: "mock".into(),
        base_url: server.uri(),
        api_key: Some("test-key".into()),
        max_rps: 50,
        timeout_ms: 2000,
    }])
    .unwrap();

    let wallet = TonAddress::new(0, [0x55; 32]);
    let info = pool.get_account_state(&wallet).await.unwrap();
    assert_eq!(info.balance, NanoAmount::new(15_000_000_000));
    assert!(info.status.is_active());
    assert_eq!(info.last_lt, 42_000_001);

    let processed = pool
        .is_highload_query_processed(&wallet, QueryId23::new(0, 5).unwrap())
        .await
        .unwrap();
    assert!(processed);
}
