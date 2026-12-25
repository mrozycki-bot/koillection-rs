use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::Utc;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use pkcs8::LineEnding;
use rand::rngs::OsRng;
use ring::digest::{digest, SHA256};
use rsa::pkcs1::DecodeRsaPrivateKey;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey};
use rsa::RsaPrivateKey;
use serde::{Deserialize, Serialize};

const PASSWORD_FINGERPRINT_BYTES: usize = 16;

/// How long a login lasts, both the token and the cookie that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginLifetime {
    /// 24 hours: API clients, and the web app without "Stay signed in"
    Day,
    /// As long as "Remember me" in Legacy PHP
    Month,
}

impl LoginLifetime {
    pub fn seconds(self) -> u32 {
        match self {
            Self::Day => 86_400,
            Self::Month => 2_628_000,
        }
    }

    /// The lifetime that was chosen for the login of an existing token, for one that replaces it.
    pub fn of(claims: &JwtClaims) -> Self {
        if claims.exp.saturating_sub(claims.iat) > i64::from(Self::Day.seconds()) {
            Self::Month
        } else {
            Self::Day
        }
    }
}

/// A new token with its lifetime.
#[derive(Debug)]
pub struct LoginToken {
    pub token: String,
    pub lifetime: LoginLifetime,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JwtClaims {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<String>,
    pub username: String,
    pub roles: Vec<String>,
    pub iat: i64,
    pub exp: i64,
    /// Fingerprint of the password hash the token was issued for, see [`password_fingerprint`].
    /// Tokens issued by Legacy PHP do not have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pwf: Option<String>,
}

/// Truncated SHA-256 of a stored password hash. A token carries it so that it stops being valid
/// once the stored hash changes, whoever changed it (this server, Legacy PHP or plain SQL).
pub fn password_fingerprint(password_hash: &str) -> String {
    digest(&SHA256, password_hash.as_bytes()).as_ref()[..PASSWORD_FINGERPRINT_BYTES]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub struct JwtManager {
    encoding_key: EncodingKey,
    decoding_key: DecodingKey,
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
        })
    }

    /// Signs a token bound to the user's current password hash. Request handlers must go through
    /// `routes::auth::issue_token`, which refuses disabled users.
    pub fn sign(
        &self,
        user_id: &str,
        username: &str,
        roles: Vec<String>,
        password_hash: &str,
        lifetime: LoginLifetime,
    ) -> Result<LoginToken> {
        let now = Utc::now().timestamp();
        let claims = JwtClaims {
            sub: Some(user_id.to_string()),
            username: username.to_string(),
            roles,
            iat: now,
            exp: now + i64::from(lifetime.seconds()),
            pwf: Some(password_fingerprint(password_hash)),
        };
        let header = Header::new(Algorithm::RS256);
        let token = jsonwebtoken::encode(&header, &claims, &self.encoding_key)
            .context("Failed to sign RS256 JWT")?;
        Ok(LoginToken { token, lifetime })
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
                "$2y$10$stored-hash",
                LoginLifetime::Day,
            )
            .expect("sign jwt")
            .token;
        assert_eq!(token.split('.').count(), 3);

        let claims = manager2.verify(&token).expect("verify jwt");
        assert_eq!(
            claims.sub.as_deref(),
            Some("01950000-0000-7000-8000-000000000001")
        );
        assert_eq!(claims.username, "alice");
        assert!(claims.roles.contains(&"ROLE_ADMIN".to_string()));
        assert_eq!(claims.pwf, Some(password_fingerprint("$2y$10$stored-hash")));

        // 5. Tampered token must fail
        let tampered = format!("{token}x");
        assert!(manager2.verify(&tampered).is_err());
    }

    #[test]
    fn a_token_keeps_the_lifetime_that_was_chosen() {
        let key = RsaPrivateKey::new(&mut OsRng, 2048).expect("generate rsa key");
        let manager = JwtManager::from_private_key(&key).expect("jwt manager");
        for (lifetime, seconds) in [
            (LoginLifetime::Day, 86_400),
            (LoginLifetime::Month, 2_628_000),
        ] {
            let login = manager
                .sign(
                    "user-1",
                    "alice",
                    Vec::new(),
                    "$2y$10$stored-hash",
                    lifetime,
                )
                .expect("sign");
            let claims = manager.verify(&login.token).expect("verify");
            assert_eq!(claims.exp - claims.iat, seconds);
            assert_eq!(login.lifetime, lifetime);
            assert_eq!(LoginLifetime::of(&claims), lifetime);
        }
    }

    #[test]
    fn password_fingerprint_is_short_and_depends_on_the_hash() {
        let fingerprint = password_fingerprint("$2y$10$first");
        assert_eq!(fingerprint.len(), PASSWORD_FINGERPRINT_BYTES * 2);
        assert_eq!(fingerprint, password_fingerprint("$2y$10$first"));
        assert_ne!(fingerprint, password_fingerprint("$2y$10$second"));
    }

    #[test]
    fn decrypts_openssl_legacy_php_3des_pkcs8_private_key() {
        let mut rng = OsRng;
        let key = RsaPrivateKey::new(&mut rng, 2048).expect("generate rsa key");
        let pkcs8_der = key.to_pkcs8_der().expect("to pkcs8 der");
        let pki = pkcs8::PrivateKeyInfo::try_from(pkcs8_der.as_bytes()).expect("parse pki");

        // Encrypt using PBES2 + PBKDF2-HMAC-SHA1 + DES-EDE3-CBC (OID 1.2.840.113549.3.7),
        // matching OpenSSL / Legacy PHP lexik/jwt-authentication-bundle key generation.
        let salt = [0x11u8; 8];
        let iv = [0x22u8; 8];
        let pbe_params = pkcs5::pbes2::Parameters {
            kdf: pkcs5::pbes2::Kdf::Pbkdf2(pkcs5::pbes2::Pbkdf2Params {
                salt: &salt,
                iteration_count: 2048,
                key_length: None,
                prf: pkcs5::pbes2::Pbkdf2Prf::HmacWithSha1,
            }),
            encryption: pkcs5::pbes2::EncryptionScheme::DesEde3Cbc { iv: &iv },
        };
        let encrypted_doc = pki
            .encrypt_with_params(pbe_params, "legacy-php-passphrase")
            .expect("encrypt with 3des");
        let encrypted_pem = encrypted_doc
            .to_pem("ENCRYPTED PRIVATE KEY", LineEnding::LF)
            .expect("encode pem");

        let dir = TempDir::new().expect("tempdir");
        let priv_path = dir.path().join("private.pem");
        let pub_path = dir.path().join("public.pem");
        fs::write(&priv_path, encrypted_pem.as_bytes()).expect("write 3des private.pem");

        let manager = JwtManager::load_or_generate(&priv_path, &pub_path, "legacy-php-passphrase")
            .expect("load 3des-encrypted legacy PHP private key");
        let token = manager
            .sign(
                "user-1",
                "dropin_admin",
                vec!["ROLE_ADMIN".to_string()],
                "$2y$10$stored-hash",
                LoginLifetime::Day,
            )
            .expect("sign")
            .token;
        let claims = manager.verify(&token).expect("verify");
        assert_eq!(claims.username, "dropin_admin");
    }

    #[test]
    fn verifies_legacy_php_jwt_without_sub_claim() {
        let mut rng = OsRng;
        let key = RsaPrivateKey::new(&mut rng, 2048).expect("generate rsa key");
        let manager = JwtManager::from_private_key(&key).expect("jwt manager");

        // Legacy PHP lexik/jwt-authentication-bundle emits { iat, exp, roles, username } without `sub`
        let now = Utc::now().timestamp();
        let legacy_payload = serde_json::json!({
            "iat": now,
            "exp": now + 3600,
            "roles": ["ROLE_ADMIN", "ROLE_USER"],
            "username": "dropin_admin"
        });
        let token = jsonwebtoken::encode(
            &Header::new(Algorithm::RS256),
            &legacy_payload,
            &manager.encoding_key,
        )
        .expect("sign legacy php jwt");

        let claims = manager
            .verify(&token)
            .expect("verify legacy php jwt without sub");
        assert_eq!(claims.sub, None);
        assert_eq!(claims.pwf, None);
        assert_eq!(claims.username, "dropin_admin");
        assert!(claims.roles.contains(&"ROLE_ADMIN".to_string()));
    }
}
