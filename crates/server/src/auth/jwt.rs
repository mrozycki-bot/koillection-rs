use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::Utc;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use pkcs8::LineEnding;
use rand::rngs::OsRng;
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey};
use rsa::RsaPrivateKey;
use serde::{Deserialize, Serialize};

const DEFAULT_TTL_SECONDS: i64 = 86_400; // 24 hours

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JwtClaims {
    pub sub: String,
    pub username: String,
    pub roles: Vec<String>,
    pub iat: i64,
    pub exp: i64,
}

pub struct JwtManager {
    encoding_key: EncodingKey,
    decoding_key: DecodingKey,
    ttl_seconds: i64,
}

impl JwtManager {
    /// Loads an existing RSA keypair (supporting passphrase-encrypted PKCS#8 PEM) or generates
    /// a new 2048-bit RSA keypair if the files do not exist.
    pub fn load_or_generate(
        private_key_path: &Path,
        public_key_path: &Path,
        passphrase: &str,
    ) -> Result<Self> {
        let private_key = if private_key_path.exists() {
            let pem = fs::read_to_string(private_key_path).with_context(|| {
                format!(
                    "Failed to read JWT private key from {}",
                    private_key_path.display()
                )
            })?;
            decode_private_key_pem(&pem, passphrase).with_context(|| {
                format!(
                    "Failed to decode JWT private key from {}",
                    private_key_path.display()
                )
            })?
        } else {
            tracing::info!(
                path = %private_key_path.display(),
                "JWT private key not found; generating new 2048-bit RSA keypair"
            );
            let mut rng = OsRng;
            let key = RsaPrivateKey::new(&mut rng, 2048).context("Failed to generate RSA key")?;

            if let Some(parent) = private_key_path.parent() {
                fs::create_dir_all(parent)?;
            }
            if let Some(parent) = public_key_path.parent() {
                fs::create_dir_all(parent)?;
            }

            let priv_pem = if passphrase.is_empty() {
                key.to_pkcs8_pem(LineEnding::LF)
                    .context("Failed to encode PKCS#8 private key")?
            } else {
                key.to_pkcs8_encrypted_pem(&mut rng, passphrase, LineEnding::LF)
                    .context("Failed to encrypt PKCS#8 private key")?
            };
            fs::write(private_key_path, priv_pem.as_bytes()).with_context(|| {
                format!(
                    "Failed to write JWT private key to {}",
                    private_key_path.display()
                )
            })?;

            let pub_pem = key
                .to_public_key()
                .to_public_key_pem(LineEnding::LF)
                .context("Failed to encode public key PEM")?;
            fs::write(public_key_path, pub_pem.as_bytes()).with_context(|| {
                format!(
                    "Failed to write JWT public key to {}",
                    public_key_path.display()
                )
            })?;

            key
        };

        Self::from_private_key(&private_key)
    }

    /// Creates a `JwtManager` from an `RsaPrivateKey` (deriving the matching public key).
    pub fn from_private_key(private_key: &RsaPrivateKey) -> Result<Self> {
        let unencrypted_priv_pem = private_key
            .to_pkcs8_pem(LineEnding::LF)
            .context("Failed to export unencrypted PKCS#8 PEM")?;
        let pub_pem = private_key
            .to_public_key()
            .to_public_key_pem(LineEnding::LF)
            .context("Failed to export public key PEM")?;

        let encoding_key = EncodingKey::from_rsa_pem(unencrypted_priv_pem.as_bytes())
            .context("Failed to construct JWT encoding key")?;
        let decoding_key = DecodingKey::from_rsa_pem(pub_pem.as_bytes())
            .context("Failed to construct JWT decoding key")?;

        Ok(Self {
            encoding_key,
            decoding_key,
            ttl_seconds: DEFAULT_TTL_SECONDS,
        })
    }

    pub fn sign(&self, user_id: &str, username: &str, roles: Vec<String>) -> Result<String> {
        let now = Utc::now().timestamp();
        let claims = JwtClaims {
            sub: user_id.to_string(),
            username: username.to_string(),
            roles,
            iat: now,
            exp: now + self.ttl_seconds,
        };
        let header = Header::new(Algorithm::RS256);
        jsonwebtoken::encode(&header, &claims, &self.encoding_key)
            .context("Failed to sign RS256 JWT")
    }

    pub fn verify(&self, token: &str) -> Result<JwtClaims> {
        let validation = Validation::new(Algorithm::RS256);
        let data = jsonwebtoken::decode::<JwtClaims>(token, &self.decoding_key, &validation)
            .context("Failed to verify RS256 JWT")?;
        Ok(data.claims)
    }
}

fn decode_private_key_pem(pem: &str, passphrase: &str) -> Result<RsaPrivateKey> {
    if pem.contains("BEGIN ENCRYPTED PRIVATE KEY") {
        RsaPrivateKey::from_pkcs8_encrypted_pem(pem, passphrase)
            .context("Failed to decrypt PKCS#8 encrypted private key")
    } else if pem.contains("BEGIN RSA PRIVATE KEY") {
        RsaPrivateKey::from_pkcs1_pem(pem).context("Failed to decode PKCS#1 RSA private key")
    } else {
        RsaPrivateKey::from_pkcs8_pem(pem).context("Failed to decode PKCS#8 RSA private key")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn generates_loads_encrypted_keypair_and_roundtrips_jwt() {
        let dir = TempDir::new().expect("tempdir");
        let priv_path = dir.path().join("jwt/private.pem");
        let pub_path = dir.path().join("jwt/public.pem");
        let passphrase = "test-passphrase-123";

        // 1. Auto-generate encrypted keypair
        let manager1 =
            JwtManager::load_or_generate(&priv_path, &pub_path, passphrase).expect("generate keys");
        assert!(priv_path.exists());
        assert!(pub_path.exists());
        let pem_content = fs::read_to_string(&priv_path).expect("read private pem");
        assert!(pem_content.contains("BEGIN ENCRYPTED PRIVATE KEY"));

        // 2. Reload with correct passphrase
        let manager2 =
            JwtManager::load_or_generate(&priv_path, &pub_path, passphrase).expect("reload keys");

        // 3. Wrong passphrase must fail
        assert!(JwtManager::load_or_generate(&priv_path, &pub_path, "wrong-pass").is_err());

        // 4. Sign with manager1, verify with manager2
        let token = manager1
            .sign(
                "01950000-0000-7000-8000-000000000001",
                "alice",
                vec!["ROLE_ADMIN".to_string(), "ROLE_USER".to_string()],
            )
            .expect("sign jwt");
        assert_eq!(token.split('.').count(), 3);

        let claims = manager2.verify(&token).expect("verify jwt");
        assert_eq!(claims.sub, "01950000-0000-7000-8000-000000000001");
        assert_eq!(claims.username, "alice");
        assert!(claims.roles.contains(&"ROLE_ADMIN".to_string()));

        // 5. Tampered token must fail
        let tampered = format!("{token}x");
        assert!(manager2.verify(&tampered).is_err());
    }
}
