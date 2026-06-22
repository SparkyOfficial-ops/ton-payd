use async_trait::async_trait;
use ed25519_dalek::{Signer, SigningKey, Verifier, VerifyingKey};
use rand::rngs::OsRng;
use rand::RngCore;
use secrecy::{ExposeSecret, SecretBox};
use zeroize::Zeroize;

use crate::CryptoError;

/// Pluggable Ed25519 signing abstraction for Highload Wallet v3 external messages.
///
/// Pay-In-only deployments never instantiate a `PayoutSigner` (zero-trust by default).
#[async_trait]
pub trait PayoutSigner: Send + Sync {
    async fn public_key(&self) -> Result<[u8; 32], CryptoError>;
    async fn sign_hash(&self, message_hash: &[u8; 32]) -> Result<[u8; 64], CryptoError>;
    fn signer_kind(&self) -> &'static str;
}

/// Local Ed25519 signer whose 32-byte seed is held in a `secrecy::SecretBox` and zeroized on drop.
pub struct InMemorySigner {
    seed: SecretBox<[u8; 32]>,
    public_key: [u8; 32],
}

impl InMemorySigner {
    pub fn generate() -> Self {
        let mut raw = [0u8; 32];
        OsRng.fill_bytes(&mut raw);
        let signer = Self::from_seed_bytes(raw);
        raw.zeroize();
        signer
    }

    pub fn from_seed_bytes(mut seed: [u8; 32]) -> Self {
        let sk = SigningKey::from_bytes(&seed);
        let pk = sk.verifying_key().to_bytes();
        let boxed = SecretBox::new(Box::new(seed));
        seed.zeroize();
        Self {
            seed: boxed,
            public_key: pk,
        }
    }

    pub fn public_key_bytes(&self) -> [u8; 32] {
        self.public_key
    }

    /// Exposes a temporary zeroizable copy of the seed strictly for encrypted keystore export.
    pub fn export_seed_copy(&self) -> SecretBox<[u8; 32]> {
        let mut copy = *self.seed.expose_secret();
        let boxed = SecretBox::new(Box::new(copy));
        copy.zeroize();
        boxed
    }
}

#[async_trait]
impl PayoutSigner for InMemorySigner {
    async fn public_key(&self) -> Result<[u8; 32], CryptoError> {
        Ok(self.public_key)
    }

    async fn sign_hash(&self, message_hash: &[u8; 32]) -> Result<[u8; 64], CryptoError> {
        let signing_key = SigningKey::from_bytes(self.seed.expose_secret());
        let sig = signing_key.sign(message_hash);
        Ok(sig.to_bytes())
    }

    fn signer_kind(&self) -> &'static str {
        "in_memory_ed25519"
    }
}

/// Verifies an Ed25519 signature over a 32-byte cell representation hash.
pub fn verify_ed25519_hash(
    public_key: &[u8; 32],
    message_hash: &[u8; 32],
    signature: &[u8; 64],
) -> Result<(), CryptoError> {
    let vk = VerifyingKey::from_bytes(public_key)
        .map_err(|e| CryptoError::InvalidKey(e.to_string()))?;
    let sig = ed25519_dalek::Signature::from_bytes(signature);
    vk.verify(message_hash, &sig)
        .map_err(|_| CryptoError::InvalidSignature("ed25519 verification failed".into()))
}
