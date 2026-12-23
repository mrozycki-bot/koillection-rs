//! Moves stored GitHub credentials to the current `APP_SECRET` at startup.

use sqlx::{FromRow, PgPool};

use super::crypto::{decrypt_secret, encrypt_secret, PREFIX};
use crate::config::PUBLIC_DEFAULT_APP_SECRET;

/// Secrets that earlier versions accepted although they protect nothing.
const INSECURE_SECRETS: [&str; 2] = [PUBLIC_DEFAULT_APP_SECRET, ""];

#[derive(Debug, PartialEq, Eq)]
enum Rotation {
    /// Already uses the current secret, or is not encrypted.
    Unchanged,
    Reencrypted {
        value: String,
        /// The old secret was public, so the credential itself should be replaced.
        was_exposed: bool,
    },
    /// No known secret decrypts it.
    Undecryptable,
}

fn rotate(stored: &str, current: &str, previous: Option<&str>) -> Result<Rotation, String> {
    if !stored.starts_with(PREFIX) || decrypt_secret(stored, current).is_ok() {
        return Ok(Rotation::Unchanged);
    }
    for old in previous.into_iter().chain(INSECURE_SECRETS) {
        if let Ok(plaintext) = decrypt_secret(stored, old) {
            return Ok(Rotation::Reencrypted {
                value: encrypt_secret(&plaintext, current)?,
                was_exposed: INSECURE_SECRETS.contains(&old),
            });
        }
    }
    Ok(Rotation::Undecryptable)
}

#[derive(FromRow)]
struct CredentialRow {
    id: String,
    owner_id: String,
    pat_token: Option<String>,
    ssh_private_key: Option<String>,
}

/// Re-encrypts credentials that use `previous` or an insecure old default with `current`.
///
/// Credentials that no known secret decrypts are kept as they are and logged, so they work again
/// once the right `APP_SECRET_PREVIOUS` is set.
pub async fn reencrypt_stored_credentials(
    pool: &PgPool,
    current: &str,
    previous: Option<&str>,
) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;
    // The row locks make a second server that starts at the same time wait here. It then reads the
    // new values and leaves them alone. The order prevents deadlocks.
    let rows: Vec<CredentialRow> = sqlx::query_as(
        "SELECT id, owner_id, pat_token, ssh_private_key FROM koi_github_pages_config \
         WHERE pat_token IS NOT NULL OR ssh_private_key IS NOT NULL \
         ORDER BY id FOR UPDATE",
    )
    .fetch_all(&mut *tx)
    .await?;

    let mut reencrypted = 0_usize;
    let mut exposed_owners = Vec::new();
    for mut row in rows {
        let mut changed = false;
        let mut exposed = false;
        for (kind, credential) in [
            ("access token", &mut row.pat_token),
            ("SSH key", &mut row.ssh_private_key),
        ] {
            let Some(stored) = credential.as_deref() else {
                continue;
            };
            match rotate(stored, current, previous).map_err(anyhow::Error::msg)? {
                Rotation::Unchanged => {}
                Rotation::Reencrypted { value, was_exposed } => {
                    *credential = Some(value);
                    changed = true;
                    exposed |= was_exposed;
                    reencrypted += 1;
                }
                Rotation::Undecryptable => tracing::warn!(
                    owner_id = %row.owner_id,
                    credential = kind,
                    "Cannot decrypt a stored GitHub credential. Set APP_SECRET_PREVIOUS to the \
                     secret it was saved with, or enter the credential again"
                ),
            }
        }
        if changed {
            sqlx::query(
                "UPDATE koi_github_pages_config SET pat_token = $1, ssh_private_key = $2 \
                 WHERE id = $3",
            )
            .bind(&row.pat_token)
            .bind(&row.ssh_private_key)
            .bind(&row.id)
            .execute(&mut *tx)
            .await?;
        }
        if exposed {
            exposed_owners.push(row.owner_id);
        }
    }
    tx.commit().await?;

    if reencrypted > 0 {
        tracing::info!(
            reencrypted,
            "Re-encrypted stored GitHub credentials with the current APP_SECRET"
        );
    }
    for owner_id in exposed_owners {
        tracing::warn!(
            owner_id = %owner_id,
            "A stored GitHub credential was encrypted with a publicly known secret. Replace the \
             access token or deploy key"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "github_pat_example";

    fn encrypted_with(secret: &str) -> String {
        encrypt_secret(TOKEN, secret).expect("encrypt")
    }

    fn assert_reencrypted(rotation: Rotation, current: &str, expect_exposed: bool) {
        let Rotation::Reencrypted { value, was_exposed } = rotation else {
            panic!("expected a re-encrypted credential, got {rotation:?}");
        };
        assert_eq!(decrypt_secret(&value, current).as_deref(), Ok(TOKEN));
        assert_eq!(was_exposed, expect_exposed);
        // A second start has nothing left to do
        assert_eq!(rotate(&value, current, None), Ok(Rotation::Unchanged));
    }

    #[test]
    fn reencrypts_from_the_old_default() {
        for old in ["dev-app-secret", ""] {
            let stored = encrypted_with(old);
            assert_reencrypted(rotate(&stored, "new", None).unwrap(), "new", true);
            // Also when APP_SECRET_PREVIOUS names another secret
            assert_reencrypted(rotate(&stored, "new", Some("other")).unwrap(), "new", true);
        }
    }

    #[test]
    fn reencrypts_from_the_previous_secret() {
        let stored = encrypted_with("old");
        assert_reencrypted(rotate(&stored, "new", Some("old")).unwrap(), "new", false);
    }

    #[test]
    fn reports_the_old_default_as_exposed_when_given_as_previous_secret() {
        let stored = encrypted_with("dev-app-secret");
        assert_reencrypted(
            rotate(&stored, "new", Some("dev-app-secret")).unwrap(),
            "new",
            true,
        );
    }

    #[test]
    fn leaves_credentials_with_the_current_secret_alone() {
        let stored = encrypted_with("new");
        assert_eq!(rotate(&stored, "new", Some("old")), Ok(Rotation::Unchanged));
    }

    #[test]
    fn keeps_credentials_that_no_known_secret_decrypts() {
        let stored = encrypted_with("forgotten");
        assert_eq!(
            rotate(&stored, "new", Some("old")),
            Ok(Rotation::Undecryptable)
        );
        assert_eq!(
            rotate("enc:v1:not base64", "new", None),
            Ok(Rotation::Undecryptable)
        );
    }
}
