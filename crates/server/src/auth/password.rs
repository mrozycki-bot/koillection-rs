use std::borrow::Cow;
use std::hint::black_box;
use std::sync::LazyLock;
use std::thread::available_parallelism;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use argon2::{Argon2, PasswordHash, PasswordVerifier};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ring::digest::{digest, SHA512};
use tokio::sync::Semaphore;

/// The cost Symfony uses.
const BCRYPT_COST: u32 = 13;
const BCRYPT_MIN_COST: u32 = 4;
/// No password matches this, and checking takes as long as for a real hash.
pub const HASH_OF_UNKNOWN_USER: &str = "";
/// Hashes of earlier versions of this server; Symfony's have a higher cost.
const EARLIER_HASH_PREFIX: &str = "$2y$10$";
/// Bcrypt ignores everything after this.
const BCRYPT_MAX_BYTES: usize = 72;
/// Symfony refuses to hash or check longer passwords.
const MAX_PASSWORD_BYTES: usize = 4096;

/// Limits how many passwords are hashed at once: each uses a whole CPU core, and Argon2 also 64 MB.
static HASHING: LazyLock<Semaphore> =
    LazyLock::new(|| Semaphore::new(available_parallelism().map_or(1, usize::from)));

/// Why `password` cannot be used as a new password, or `None` if it can. Do not call this at login:
/// existing passwords may break the rule.
///
/// Gives the same answers as the pattern in PHP's `App\Entity\User`:
/// `/(?=^.{8,}$)((?=.*\d)|(?=.*\W+))(?![.\n])(?=.*[A-Za-z]).*$/`, which looks at bytes, not characters.
pub fn password_problem(password: &str) -> Option<&'static str> {
    if password.len() > MAX_PASSWORD_BYTES {
        return Some("Password must not be longer than 4096 bytes.");
    }
    if password.starts_with('.') {
        return Some("Password must not start with a dot.");
    }

    // `$` also matches before a line break at the end
    let line = password.strip_suffix('\n').unwrap_or(password);
    let follows_rule = line.len() >= 8
        && !line.contains('\n')
        && line.bytes().any(|b| b.is_ascii_alphabetic())
        && password
            .bytes()
            .any(|b| !b.is_ascii_alphabetic() && b != b'_');
    (!follows_rule).then_some(
        "Password must have at least 8 characters, with a letter and a number or symbol \
         (an underscore does not count).",
    )
}

/// Hashes a new password as Symfony does (`$2y$` bcrypt).
pub async fn hash_password(plain: &str) -> Result<String> {
    let plain = plain.to_string();
    run_hashing(move || hash_blocking(&plain)).await?
}

/// Verifies a plaintext password against a stored hash of this server or the PHP version.
/// Supports bcrypt (`$2y$`, `$2b$`, `$2a$`) and Argon2 (`$argon2id$`, `$argon2i$`, `$argon2d$`).
/// A wrong password takes equally long for every hash, so use [`HASH_OF_UNKNOWN_USER`] when there
/// is no user.
pub async fn verify_password(plain: &str, hash: &str) -> bool {
    let (plain, hash) = (plain.to_string(), hash.to_string());
    run_hashing(move || verify_blocking(&plain, &hash))
        .await
        .unwrap_or_else(|err| {
            tracing::error!(error = %err, "Failed to verify a password");
            false
        })
}

/// Runs `work` outside the async threads.
async fn run_hashing<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    let permit = HASHING.acquire().await?;
    tokio::task::spawn_blocking(move || {
        // Held until the work ends, even if the request is cancelled
        let _permit = permit;
        work()
    })
    .await
    .context("Password hashing task failed")
}

fn hash_blocking(plain: &str) -> Result<String> {
    let hashed = bcrypt::hash_with_result(&*bcrypt_input(plain), BCRYPT_COST)
        .map_err(|err| anyhow!("Failed to hash password with bcrypt: {err}"))?;
    Ok(hashed.format_for_version(bcrypt::Version::TwoY))
}

fn verify_blocking(plain: &str, hash: &str) -> bool {
    let (is_right, work) = check(plain, hash);
    if !is_right {
        work.fill_up();
    }
    is_right
}

/// What a check has cost so far.
enum Work {
    BcryptRounds(u64),
    Argon2(Duration),
}

impl Work {
    /// Makes every refused password take as long as one hash with the current cost. Otherwise the
    /// time would tell whether a user exists, because older hashes are cheaper.
    fn fill_up(self) {
        match self {
            Self::BcryptRounds(rounds) => missing_costs(rounds).for_each(burn),
            // Its speed differs between computers, so this compares the times
            Self::Argon2(argon2_time) => {
                const PART_COST: u32 = 7;
                const PARTS: u32 = 1 << (BCRYPT_COST - PART_COST);
                let started = Instant::now();
                for part in 1..=PARTS {
                    burn(PART_COST);
                    let elapsed = started.elapsed();
                    if argon2_time + elapsed >= elapsed / part * PARTS {
                        break;
                    }
                }
            }
        }
    }
}

/// The costs of the bcrypt hashes that together with `rounds` make up one with the current cost.
fn missing_costs(rounds: u64) -> impl Iterator<Item = u32> {
    let missing = (1_u64 << BCRYPT_COST).saturating_sub(rounds);
    (BCRYPT_MIN_COST..=BCRYPT_COST).filter(move |cost| missing >> cost & 1 == 1)
}

fn burn(cost: u32) {
    let _ = black_box(bcrypt::hash_with_salt("unused", cost, [0; 16]));
}

fn check(plain: &str, hash: &str) -> (bool, Work) {
    // Also for unknown users, because it takes a while for very long passwords
    let input = bcrypt_input(plain);
    let symfony_accepts_length = plain.len() <= MAX_PASSWORD_BYTES;

    if !plain.is_empty() && symfony_accepts_length && hash.starts_with("$argon2") {
        let started = Instant::now();
        let is_right = PasswordHash::new(hash).is_ok_and(|parsed| {
            Argon2::default()
                .verify_password(plain.as_bytes(), &parsed)
                .is_ok()
        });
        return (is_right, Work::Argon2(started.elapsed()));
    }

    let mut rounds = 0;
    let mut matches = |input: &str| match bcrypt::verify(input, hash) {
        Ok(is_right) => {
            rounds += hash
                .parse::<bcrypt::HashParts>()
                .map_or(0, |parts| 1_u64 << parts.get_cost());
            is_right
        }
        Err(_) => false,
    };
    let is_bcrypt = ["$2y$", "$2b$", "$2a$"]
        .iter()
        .any(|prefix| hash.starts_with(prefix));
    let is_right = !plain.is_empty()
        && is_bcrypt
        && (symfony_accepts_length && matches(&input)
            // Earlier versions of this server gave every password to bcrypt unchanged
            || input != plain && hash.starts_with(EARLIER_HASH_PREFIX) && matches(plain));
    (is_right, Work::BcryptRounds(rounds))
}

/// What Symfony gives to bcrypt: a digest of passwords that bcrypt would cut off.
fn bcrypt_input(plain: &str) -> Cow<'_, str> {
    if plain.len() > BCRYPT_MAX_BYTES || plain.contains('\0') {
        STANDARD.encode(digest(&SHA512, plain.as_bytes())).into()
    } else {
        plain.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NUL: &str = "abc\0defgh1";

    fn long() -> String {
        "Correct horse battery staple 1 ".repeat(3)
    }

    #[test]
    fn password_rule_matches_php() {
        // Each answer is the one of PHP's preg_match with the pattern in App\Entity\User
        for accepted in [
            "Password123!",
            "aaaaaaa1",
            "1234567a",
            "aaaaaaa!",
            "a       ",
            "aaaaaa a",
            "aaaa\0aaa",
            "a.......",
            // PHP counts bytes, and every byte outside ASCII is a symbol
            "aaaaaaé",
            "aż🔒1",
            // The pattern allows one line break at the end
            "aaaaaaa1\n",
            "aaaaaaaa\n",
            "aaaaaaa\r",
        ] {
            assert_eq!(password_problem(accepted), None, "{accepted:?}");
        }
        for refused in [
            "",
            "aaaaaa1",
            "aaaaaaaa",
            "aaaaaaa_",
            "12345678",
            "!!!!!!!!",
            "1234567_",
            "żółćżółć",
            ".aaaaaa1",
            "\naaaaaaa1",
            "aaaa1\naaaaaaaa1",
            "aaaaaa1\n",
            "aaaaaaa1\n\n",
        ] {
            assert!(password_problem(refused).is_some(), "{refused:?}");
        }
    }

    #[test]
    fn refuses_passwords_that_symfony_cannot_hash() {
        assert_eq!(password_problem(&"a1".repeat(2048)), None);
        assert!(password_problem(&"a1".repeat(2049)).is_some());
    }

    #[test]
    fn verifies_legacy_php_e2e_bcrypt_hash() {
        // Exact hash from e2e/fixtures/shared/db.ts for "Password123!"
        let legacy_hash = "$2y$10$9DxLbrCAxYdK3k82uj5T8eM24emT.8sRnw6chEgzu88QfqWcebeVS";
        assert!(verify_blocking("Password123!", legacy_hash));
        assert!(!verify_blocking("WrongPassword1!", legacy_hash));
    }

    #[test]
    fn verifies_symfony_hashes() {
        // Made by Symfony's "auto" hasher in the PHP version of Koillection
        for (password, hash) in [
            (
                "Password123!".to_string(),
                "$2y$13$eHwH7s.2PjGSsXrESHb5d.giYqR5SL3Tv4JUQ4/5ruF.lJiIPzQrq",
            ),
            (
                "a1".repeat(36),
                "$2y$13$izHxvmH6cNQlyTmrarLFIuuab90dk4VmmsRMXZF/4aAIsJ4Ppv5w2",
            ),
            (
                "a1".repeat(36) + "b",
                "$2y$13$AQS8m4wz2ZNqpkpgs5tpU.4zNwrnDgLI9MyhPny/UkoXXbmbtlQcu",
            ),
            (
                long(),
                "$2y$13$s9MG3orb6oHUZSZu9lBor.UJkdsNDhA/vtwkHd288QkrQ8XTVhlNK",
            ),
            (
                "Zażółć gęślą jaźń 🔒1".to_string(),
                "$2y$13$54Ta9r5eWogjQpaKR1MTKem4KLgbQC2HUuURLpODGhja.oFXTx30W",
            ),
            (
                "żółć".repeat(10) + "a",
                "$2y$13$hn7AcY8sqFgnbEV3/uvGYePV4lbTSWpNQCMVAN8vcPBNgqaLP1SU.",
            ),
            (
                NUL.to_string(),
                "$2y$13$2EADOXdniCD1sE.1WwAM9u4OFQg45f8mJRfVndoTDYROd0Okl8Q1G",
            ),
            (
                "a1".repeat(2048),
                "$2y$13$9XIWx2e14rLi1Jc74jIo1OQs6CW1v8Vo5cZlEzEziXbmdmdf4xle.",
            ),
            // By its Argon2 hasher
            (
                long(),
                "$argon2id$v=19$m=65536,t=4,p=1$dRLGpjE1iacH3vPMPjvBWw$xxvhGCNx+QFx4Esm8PKm5vtH81lM8QoBZ49cffNCS7E",
            ),
            (
                NUL.to_string(),
                "$argon2id$v=19$m=65536,t=4,p=1$Uy4q9WAalXCWPTvX2QMrmA$Q/6IScMSjOmGNSsf95ALn4Ge+4HbZlnak22MKvgjfsE",
            ),
        ] {
            assert!(verify_blocking(&password, hash), "{password:?}");
            // Bcrypt alone would ignore the end of a long password
            assert!(!verify_blocking(&format!("{password}x"), hash), "{password:?}");
        }
    }

    #[test]
    fn verifies_hashes_of_earlier_versions() {
        for (password, hash) in [
            // Breaks the rule for new passwords
            (
                "aaaaaaaa".to_string(),
                "$2y$10$PQ.AVUEKzdaNRbt96RyyMO0xY6hlQippecndKtYHWX78NbbPpp81.",
            ),
            (
                long(),
                "$2y$10$Em9RgWy0xUkEs8sTvOAnSOdpE1RYjz2Yt4HiMdnBYyECyBTVv/0Wy",
            ),
            (
                "żółć".repeat(10),
                "$2y$10$c8x7htDd9BCarkZ4vB13/e0ca1rmliCubRud7lMziQoLQpV1NWshi",
            ),
            (
                NUL.to_string(),
                "$2y$10$VgKEXuXEnxH3CI6DNbEW1uMh.MhahLB4f0BbiA0gGVTlIbkEJjtRa",
            ),
            (
                "a1".repeat(2049),
                "$2y$10$q7PEeBhxFzRMNalgudPHX.XReb40cJPUbz0YT0NllWGrE3Ow2bCd6",
            ),
        ] {
            assert!(verify_blocking(&password, hash), "{password:?}");
            assert!(
                !verify_blocking(&format!("x{password}"), hash),
                "{password:?}"
            );
        }
    }

    #[tokio::test]
    async fn hashes_and_verifies_new_passwords() {
        for password in ["S3cur3P@ss!", &long(), NUL] {
            let hash = hash_password(password).await.expect("bcrypt hash");
            assert!(hash.starts_with("$2y$13$"));
            assert!(verify_password(password, &hash).await);
            assert!(!verify_password(&format!("{password}x"), &hash).await);
        }
    }

    #[tokio::test]
    async fn hashing_does_not_block_other_tasks() {
        // This runtime has one thread, so a task that blocks would stop the timer
        let started = std::time::Instant::now();
        let hashing = tokio::spawn(hash_password("S3cur3P@ss!"));
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        assert!(!hashing.is_finished());
        let timer = started.elapsed();
        hashing.await.expect("task").expect("bcrypt hash");
        assert!(timer < started.elapsed() / 2);
    }

    #[test]
    fn refusing_costs_the_same_for_every_bcrypt_hash() {
        let hash = |cost| {
            bcrypt::hash_with_salt("Password123!", cost, [7; 16])
                .expect("bcrypt hash")
                .format_for_version(bcrypt::Version::TwoY)
        };
        let too_long = "a1".repeat(2049);
        for (plain, hash, expected_rounds) in [
            ("WrongPassword1!", hash(13), 1 << 13),
            ("WrongPassword1!", hash(10), 1 << 10),
            ("WrongPassword1!", hash(4), 1 << 4),
            // Also checked in the way of earlier versions
            (&long(), hash(10), 2 << 10),
            (&too_long, hash(10), 1 << 10),
            (&too_long, hash(13), 0),
            ("", hash(13), 0),
            ("WrongPassword1!", HASH_OF_UNKNOWN_USER.to_string(), 0),
            ("WrongPassword1!", "$2y$13$invalid".to_string(), 0),
        ] {
            let (is_right, Work::BcryptRounds(rounds)) = check(plain, &hash) else {
                panic!("{hash} is not Argon2");
            };
            assert!(!is_right);
            assert_eq!(rounds, expected_rounds, "{hash}");
            let added: u64 = missing_costs(rounds).map(|cost| 1 << cost).sum();
            assert_eq!(rounds + added, 1 << 13, "{hash}");
        }
    }

    #[test]
    fn rejects_unknown_or_malformed_hashes() {
        for hash in ["", "plaintext", "$argon2id$invalid", "$2y$13$invalid"] {
            assert!(!verify_blocking("Password123!", hash));
            assert!(!verify_blocking("", hash));
        }
    }
}
