use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Algorithm, Argon2, Params, Version,
};
use chacha20poly1305::{
    aead::{Aead, Payload},
    ChaCha20Poly1305, KeyInit, Nonce,
};

use crate::error::AppError;

pub const MAGIC: &[u8; 8] = b"NONOTE01";
const NONCE_LEN: usize = 12;
pub const KEY_LEN: usize = 32;

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).expect("os rng");
    buf
}

fn argon2() -> Argon2<'static> {
    let params = Params::new(64 * 1024, 3, 1, Some(KEY_LEN)).expect("argon2 params");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

pub fn derive_key(passphrase: &str, salt: &[u8]) -> Result<[u8; KEY_LEN], AppError> {
    let mut key = [0u8; KEY_LEN];
    argon2()
        .hash_password_into(passphrase.as_bytes(), salt, &mut key)
        .map_err(|e| AppError::Internal(format!("key derivation failed: {e}")))?;
    Ok(key)
}

pub fn hash_pass(passphrase: &str) -> Result<String, AppError> {
    let raw = random_bytes::<16>();
    let salt = SaltString::encode_b64(&raw)
        .map_err(|e| AppError::Internal(format!("salt encoding failed: {e}")))?;
    argon2()
        .hash_password(passphrase.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| AppError::Internal(format!("hash failed: {e}")))
}

pub fn verify_pass(hash: &str, passphrase: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(passphrase.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

pub fn encrypt(key: &[u8; KEY_LEN], plaintext: &[u8], aad: &[u8]) -> Vec<u8> {
    let cipher = ChaCha20Poly1305::new(key.into());
    let nonce_bytes = random_bytes::<NONCE_LEN>();
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .expect("encryption cannot fail with a fresh nonce");
    let mut out = Vec::with_capacity(MAGIC.len() + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    out
}

pub fn decrypt(key: &[u8; KEY_LEN], blob: &[u8], aad: &[u8]) -> Result<Vec<u8>, AppError> {
    if blob.len() < MAGIC.len() + NONCE_LEN || &blob[..MAGIC.len()] != MAGIC {
        return Err(AppError::BadRequest("not an encrypted nonote file".into()));
    }
    let nonce = Nonce::from_slice(&blob[MAGIC.len()..MAGIC.len() + NONCE_LEN]);
    let cipher = ChaCha20Poly1305::new(key.into());
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: &blob[MAGIC.len() + NONCE_LEN..],
                aad,
            },
        )
        .map_err(|_| AppError::BadRequest("decryption failed (wrong key or corrupted file)".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_aad() {
        let key = [7u8; KEY_LEN];
        let blob = encrypt(&key, b"hello", b"note.md");
        assert_eq!(decrypt(&key, &blob, b"note.md").unwrap(), b"hello");
        assert!(decrypt(&key, &blob, b"other.md").is_err());
    }

    #[test]
    fn tamper_fails() {
        let key = [3u8; KEY_LEN];
        let mut blob = encrypt(&key, b"hello", b"a");
        let last = blob.len() - 1;
        blob[last] ^= 1;
        assert!(decrypt(&key, &blob, b"a").is_err());
    }

    #[test]
    fn pass_hash_roundtrip() {
        let hash = hash_pass("correct horse").unwrap();
        assert!(verify_pass(&hash, "correct horse"));
        assert!(!verify_pass(&hash, "wrong"));
    }
}
