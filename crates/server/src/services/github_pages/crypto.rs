use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::digest::{digest, SHA256};
use ring::rand::{SecureRandom, SystemRandom};

pub(super) const PREFIX: &str = "enc:v1:";

fn derive_key(secret: &str) -> LessSafeKey {
    let hashed = digest(
        &SHA256,
        format!("koillection-gh-pages-v1:{secret}").as_bytes(),
    );
    let unbound = UnboundKey::new(&AES_256_GCM, hashed.as_ref())
        .expect("SHA-256 digest length always matches AES-256-GCM key length");
    LessSafeKey::new(unbound)
}

/// Encrypts a secret string (PAT or SSH private key) using AES-256-GCM keyed from `APP_SECRET`.
pub fn encrypt_secret(plaintext: &str, app_secret: &str) -> Result<String, String> {
    let key = derive_key(app_secret);
    let rng = SystemRandom::new();
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| "Failed to generate random nonce".to_string())?;

    let mut in_out = plaintext.as_bytes().to_vec();
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    key.seal_in_place_append_tag(nonce, Aad::empty(), &mut in_out)
        .map_err(|_| "Failed to encrypt secret".to_string())?;

    let mut payload = Vec::with_capacity(NONCE_LEN + in_out.len());
    payload.extend_from_slice(&nonce_bytes);
    payload.extend_from_slice(&in_out);

    Ok(format!("{PREFIX}{}", BASE64.encode(payload)))
}

/// Decrypts a secret previously encrypted by `encrypt_secret`.
pub fn decrypt_secret(stored: &str, app_secret: &str) -> Result<String, String> {
    let Some(encoded) = stored.strip_prefix(PREFIX) else {
        // Fallback if a legacy/unencrypted value is ever present
        return Ok(stored.to_string());
    };

    let mut payload = BASE64
        .decode(encoded)
        .map_err(|e| format!("Invalid encrypted secret encoding: {e}"))?;
    if payload.len() <= NONCE_LEN {
        return Err("Encrypted secret payload is truncated".to_string());
    }

    let nonce_bytes: [u8; NONCE_LEN] = payload[..NONCE_LEN]
        .try_into()
        .map_err(|_| "Invalid nonce length".to_string())?;
    let ciphertext = &mut payload[NONCE_LEN..];

    let key = derive_key(app_secret);
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let plaintext = key
        .open_in_place(nonce, Aad::empty(), ciphertext)
        .map_err(|_| {
            "Failed to decrypt stored credential (APP_SECRET may have changed)".to_string()
        })?;

    String::from_utf8(plaintext.to_vec())
        .map_err(|e| format!("Decrypted secret is not valid UTF-8: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_secret_with_aes_gcm() {
        let secret = "super-secret-app-key";
        let pat = "github_pat_11ABCDEF_example_token";
        let enc = encrypt_secret(pat, secret).expect("encrypt");
        assert!(enc.starts_with(PREFIX));
        assert_ne!(enc, pat);
        let dec = decrypt_secret(&enc, secret).expect("decrypt");
        assert_eq!(dec, pat);
    }

    #[test]
    fn fails_decryption_with_wrong_key() {
        let enc = encrypt_secret("my-ssh-key", "secret-1").expect("encrypt");
        assert!(decrypt_secret(&enc, "secret-2").is_err());
    }
}
