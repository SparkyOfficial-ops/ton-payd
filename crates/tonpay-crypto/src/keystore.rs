use std::path::Path;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use rand::rngs::OsRng;
use rand::RngCore;
use secrecy::ExposeSecret;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::{CryptoError, InMemorySigner};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KdfParams {
    pub m_cost_kib: u32,
    pub t_cost: u32,
    pub p_cost: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        // Production Argon2id parameters: 64 MiB memory, 3 iterations, 1 lane.
        Self {
            m_cost_kib: 65_536,
            t_cost: 3,
            p_cost: 1,
        }
    }
}

impl KdfParams {
    /// Lightweight parameters strictly for unit/integration tests.
    pub fn fast_for_tests() -> Self {
        Self {
            m_cost_kib: 1024,
            t_cost: 1,
            p_cost: 1,
        }
    }
}

/// On-disk encrypted keystore format (`Argon2id` + `AES-256-GCM`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedKeystore {
    pub version: u32,
    pub kdf: String,
    pub cipher: String,
    pub kdf_params: KdfParams,
    pub public_key_hex: String,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
}

impl EncryptedKeystore {
    pub const FORMAT_VERSION: u32 = 1;

    pub fn encrypt_signer(
        signer: &InMemorySigner,
        passphrase: &str,
        kdf_params: KdfParams,
    ) -> Result<Self, CryptoError> {
        let mut salt = [0u8; 16];
        let mut nonce_bytes = [0u8; 12];
        OsRng.fill_bytes(&mut salt);
        OsRng.fill_bytes(&mut nonce_bytes);

        let mut derived_key = derive_key(passphrase.as_bytes(), &salt, &kdf_params)?;
        let cipher = Aes256Gcm::new_from_slice(&derived_key)
            .map_err(|e| CryptoError::Encryption(e.to_string()))?;

        let seed_box = signer.export_seed_copy();
        let ciphertext = cipher
            .encrypt(
                Nonce::from_slice(&nonce_bytes),
                seed_box.expose_secret().as_slice(),
            )
            .map_err(|e| CryptoError::Encryption(e.to_string()))?;
        derived_key.zeroize();

        Ok(Self {
            version: Self::FORMAT_VERSION,
            kdf: "argon2id".to_string(),
            cipher: "aes-256-gcm".to_string(),
            kdf_params,
            public_key_hex: hex::encode(signer.public_key_bytes()),
            salt_b64: STANDARD.encode(salt),
            nonce_b64: STANDARD.encode(nonce_bytes),
            ciphertext_b64: STANDARD.encode(ciphertext),
        })
    }

    pub fn decrypt_signer(&self, passphrase: &str) -> Result<InMemorySigner, CryptoError> {
        if self.version != Self::FORMAT_VERSION {
            return Err(CryptoError::InvalidKey(format!(
                "unsupported keystore version {}",
                self.version
            )));
        }
        let salt = STANDARD
            .decode(&self.salt_b64)
            .map_err(|_| CryptoError::Decryption)?;
        let nonce_bytes = STANDARD
            .decode(&self.nonce_b64)
            .map_err(|_| CryptoError::Decryption)?;
        let ciphertext = STANDARD
            .decode(&self.ciphertext_b64)
            .map_err(|_| CryptoError::Decryption)?;

        if nonce_bytes.len() != 12 {
            return Err(CryptoError::Decryption);
        }

        let mut derived_key = derive_key(passphrase.as_bytes(), &salt, &self.kdf_params)?;
        let cipher =
            Aes256Gcm::new_from_slice(&derived_key).map_err(|_| CryptoError::Decryption)?;
        let mut plaintext = cipher
            .decrypt(Nonce::from_slice(&nonce_bytes), ciphertext.as_slice())
            .map_err(|_| CryptoError::Decryption)?;
        derived_key.zeroize();

        if plaintext.len() != 32 {
            plaintext.zeroize();
            return Err(CryptoError::Decryption);
        }
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&plaintext);
        plaintext.zeroize();

        let signer = InMemorySigner::from_seed_bytes(seed);
        seed.zeroize();

        if hex::encode(signer.public_key_bytes()) != self.public_key_hex {
            return Err(CryptoError::InvalidKey(
                "decrypted public key mismatch".into(),
            ));
        }
        Ok(signer)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), CryptoError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o600);
            std::fs::set_permissions(path, perms)?;
        }
        Ok(())
    }

    pub fn load_from_path(path: &Path) -> Result<Self, CryptoError> {
        let data = std::fs::read_to_string(path)?;
        let ks: Self = serde_json::from_str(&data)?;
        Ok(ks)
    }
}

fn derive_key(passphrase: &[u8], salt: &[u8], params: &KdfParams) -> Result<[u8; 32], CryptoError> {
    let argon_params = Params::new(params.m_cost_kib, params.t_cost, params.p_cost, Some(32))
        .map_err(|e| CryptoError::Kdf(e.to_string()))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, argon_params);
    let mut output = [0u8; 32];
    argon2
        .hash_password_into(passphrase, salt, &mut output)
        .map_err(|e| CryptoError::Kdf(e.to_string()))?;
    Ok(output)
}
