use anyhow::{anyhow, Result};
use argon2::{Argon2, PasswordHash, PasswordVerifier};

/// Hashes a plaintext password using PHP-compatible `$2y$` bcrypt (cost 10).
pub fn hash_password(plain: &str) -> Result<String> {
    let hashed = bcrypt::hash_with_result(plain, 10)
        .map_err(|err| anyhow!("Failed to hash password with bcrypt: {err}"))?;
    Ok(hashed.format_for_version(bcrypt::Version::TwoY))
}

/// Verifies a plaintext password against a stored PHP/Symfony password hash.
/// Supports both bcrypt (`$2y$`, `$2b$`, `$2a$`) and Argon2 (`$argon2id$`, `$argon2i$`, `$argon2d$`).
pub fn verify_password(plain: &str, hash: &str) -> bool {
    if hash.starts_with("$argon2") {
        let Ok(parsed) = PasswordHash::new(hash) else {
            return false;
        };
        return Argon2::default()
            .verify_password(plain.as_bytes(), &parsed)
            .is_ok();
    }

    if hash.starts_with("$2y$") || hash.starts_with("$2b$") || hash.starts_with("$2a$") {
        return bcrypt::verify(plain, hash).unwrap_or(false);
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use argon2::password_hash::SaltString;
    use argon2::PasswordHasher;

    #[test]
    fn verifies_legacy_php_e2e_bcrypt_hash() {
        // Exact hash from e2e/fixtures/db.ts for "Password123!"
        let legacy_hash = "$2y$10$9DxLbrCAxYdK3k82uj5T8eM24emT.8sRnw6chEgzu88QfqWcebeVS";
        assert!(verify_password("Password123!", legacy_hash));
        assert!(!verify_password("WrongPassword1!", legacy_hash));
    }

    #[test]
    fn hashes_and_verifies_2y_bcrypt() {
        let hash = hash_password("S3cur3P@ss!").expect("bcrypt hash");
        assert!(hash.starts_with("$2y$10$"));
        assert!(verify_password("S3cur3P@ss!", &hash));
        assert!(!verify_password("wrong", &hash));
    }

    #[test]
    fn verifies_argon2id_hash() {
        let salt = SaltString::from_b64("c29tZXNhbHRzb21lc2FsdA").expect("valid b64 salt");
        let hash = Argon2::default()
            .hash_password(b"ArgonPass123!", &salt)
            .expect("argon2id hash")
            .to_string();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("ArgonPass123!", &hash));
        assert!(!verify_password("WrongPass", &hash));
    }

    #[test]
    fn rejects_unknown_or_malformed_hashes() {
        assert!(!verify_password("Password123!", ""));
        assert!(!verify_password("Password123!", "plaintext"));
        assert!(!verify_password("Password123!", "$argon2id$invalid"));
    }
}
