use serde_json::json;
use tonpay_crypto::{InMemorySigner, PayoutSigner, RemoteSigner, RemoteSignerConfig};
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn remote_signer_signs_and_verifies_ed25519_hash_over_http() {
    let server = MockServer::start().await;
    let hsm_backing = InMemorySigner::generate();
    let pk = hsm_backing.public_key().await.unwrap();
    let msg_hash = [0x9au8; 32];
    let expected_sig = hsm_backing.sign_hash(&msg_hash).await.unwrap();

    Mock::given(method("GET"))
        .and(path("/v1/public-key"))
        .and(header("authorization", "Bearer hsm-secret"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "public_key_hex": hex::encode(pk)
        })))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/v1/sign"))
        .and(header("authorization", "Bearer hsm-secret"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "signature_hex": hex::encode(expected_sig)
        })))
        .mount(&server)
        .await;

    let remote = RemoteSigner::new(RemoteSignerConfig {
        endpoint_url: server.uri(),
        bearer_token: Some("hsm-secret".into()),
        client_identity_pem_path: None,
        ca_cert_pem_path: None,
        timeout_ms: 2000,
    })
    .unwrap();

    assert_eq!(remote.public_key().await.unwrap(), pk);
    let sig = remote.sign_hash(&msg_hash).await.unwrap();
    assert_eq!(sig, expected_sig);
}
