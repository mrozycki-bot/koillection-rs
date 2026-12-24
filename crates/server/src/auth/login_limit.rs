//! Limits how many wrong passwords a client may try.

use std::collections::hash_map::RandomState;
use std::collections::{HashMap, VecDeque};
use std::hash::BuildHasher;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use crate::api::client_address::ClientAddress;
use crate::api::error::ApiError;

const WINDOW: Duration = Duration::from_secs(60);
const FAILURES_PER_ACCOUNT: usize = 5;
const FAILURES_PER_ADDRESS: usize = 25;
/// Bounds the memory to a few megabytes. Beyond it the oldest failures are forgotten early, which
/// costs an attacker far more requests than it gains guesses.
const MAX_FAILURES: usize = 100_000;

/// Whose password is checked.
#[derive(Debug, Clone, Copy, Hash)]
pub enum Account<'a> {
    /// The name or email as entered. Failures count for it whether it exists or not, and not for
    /// the user behind it: otherwise status 429 would tell which names and emails exist.
    Entered(&'a str),
    /// The id of a user who is signed in. They can change their username, but not this.
    SignedIn(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Address(IpAddr),
    /// With a hash of the [`Account`], because clients choose the length of the name.
    Account(IpAddr, u64),
}

impl Key {
    fn limit(self) -> usize {
        match self {
            Self::Address(_) => FAILURES_PER_ADDRESS,
            Self::Account(..) => FAILURES_PER_ACCOUNT,
        }
    }
}

#[derive(Debug, Default)]
struct Count {
    failed: usize,
    /// Attempts that still wait for the result of the check.
    running: usize,
}

#[derive(Debug, PartialEq, Eq)]
enum Decision {
    Start,
    /// Enough attempts are running to reach the limit if all of them fail.
    Wait,
    Refuse,
}

#[derive(Debug, Default)]
struct Attempts {
    counts: HashMap<Key, Count>,
    /// Every counted failure, oldest first.
    failures: VecDeque<(Instant, Key)>,
}

impl Attempts {
    fn start(&mut self, keys: &[Key], now: Instant) -> Decision {
        while self
            .failures
            .front()
            .is_some_and(|(failed_at, _)| now.duration_since(*failed_at) >= WINDOW)
        {
            self.forget_oldest();
        }

        let reaches_limit = |with_running: bool| {
            keys.iter().any(|key| {
                self.counts.get(key).is_some_and(|count| {
                    let running = if with_running { count.running } else { 0 };
                    count.failed + running >= key.limit()
                })
            })
        };
        if reaches_limit(false) {
            return Decision::Refuse;
        }
        if reaches_limit(true) {
            return Decision::Wait;
        }
        for key in keys {
            self.counts.entry(*key).or_default().running += 1;
        }
        Decision::Start
    }

    fn finish(&mut self, keys: &[Key], succeeded: bool, now: Instant) {
        for key in keys {
            self.change(*key, |count| count.running -= 1);
            if !succeeded {
                self.counts.entry(*key).or_default().failed += 1;
                self.failures.push_back((now, *key));
            } else if matches!(key, Key::Account(..)) && self.change(*key, |count| count.failed = 0)
            {
                // Not for the address, or else an attacker could use their own account to reset it
                self.failures.retain(|(_, failed)| failed != key);
            }
        }
        while self.failures.len() > MAX_FAILURES {
            self.forget_oldest();
        }
    }

    fn forget_oldest(&mut self) {
        if let Some((_, key)) = self.failures.pop_front() {
            self.change(key, |count| count.failed -= 1);
        }
    }

    /// Changes a count, and removes it when nothing is left. Returns whether there were failures.
    fn change(&mut self, key: Key, change: impl FnOnce(&mut Count)) -> bool {
        let Some(count) = self.counts.get_mut(&key) else {
            return false;
        };
        let had_failures = count.failed > 0;
        change(count);
        if count.failed == 0 && count.running == 0 {
            self.counts.remove(&key);
        }
        had_failures
    }
}

/// Counts wrong passwords in memory: a restart forgets them.
#[derive(Debug, Default)]
pub struct LoginLimiter {
    attempts: Mutex<Attempts>,
    finished: Notify,
    hasher: RandomState,
}

impl LoginLimiter {
    /// Call this before checking a password, and [`LoginAttempt::succeeded`] if it was right.
    /// Waits while attempts that already run could use up the limit, so that parallel requests
    /// get no more guesses, and parallel logins with the right password all work.
    pub async fn start(
        self: &Arc<Self>,
        client: &ClientAddress,
        account: Account<'_>,
    ) -> Result<LoginAttempt, ApiError> {
        let account = match account {
            Account::Entered(name) => Account::Entered(name.trim()),
            Account::SignedIn(id) => Account::SignedIn(id.trim()),
        };
        let mut keys = vec![Key::Account(client.network, self.hasher.hash_one(account))];
        if !client.is_shared {
            keys.push(Key::Address(client.network));
        }

        loop {
            // Created before the check, so that no attempt can finish unnoticed in between
            let finished = self.finished.notified();
            let decision = self.lock().start(&keys, Instant::now());
            match decision {
                Decision::Start => {
                    return Ok(LoginAttempt {
                        limiter: Arc::clone(self),
                        keys,
                        succeeded: false,
                    })
                }
                Decision::Wait => finished.await,
                Decision::Refuse => {
                    return Err(ApiError::too_many_requests(
                        "Too many failed attempts. Wait a minute and try again.",
                        WINDOW,
                    ))
                }
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Attempts> {
        self.attempts.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A running check of a password. Counts as a failure unless [`LoginAttempt::succeeded`] is
/// called, also when the client disconnects.
#[derive(Debug)]
#[must_use]
pub struct LoginAttempt {
    limiter: Arc<LoginLimiter>,
    keys: Vec<Key>,
    succeeded: bool,
}

impl LoginAttempt {
    /// The password was right. Also forgets earlier failures for this account and address.
    pub fn succeeded(mut self) {
        self.succeeded = true;
    }
}

impl Drop for LoginAttempt {
    fn drop(&mut self) {
        self.limiter
            .lock()
            .finish(&self.keys, self.succeeded, Instant::now());
        self.limiter.finished.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::StatusCode;

    const ALICE: Account = Account::Entered("alice");

    fn client(last: u8) -> ClientAddress {
        ClientAddress {
            network: IpAddr::from([198, 51, 100, last]),
            is_shared: false,
        }
    }

    async fn fail(limiter: &Arc<LoginLimiter>, client: &ClientAddress, account: Account<'_>) {
        drop(limiter.start(client, account).await.expect("allowed"));
    }

    async fn is_refused(
        limiter: &Arc<LoginLimiter>,
        client: &ClientAddress,
        account: Account<'_>,
    ) -> bool {
        match limiter.start(client, account).await {
            Ok(attempt) => {
                attempt.succeeded();
                false
            }
            Err(err) => {
                assert_eq!(err.status, StatusCode::TOO_MANY_REQUESTS);
                true
            }
        }
    }

    #[tokio::test]
    async fn limits_an_account_only_for_the_address_that_failed() {
        let limiter = Arc::default();
        for _ in 0..5 {
            fail(&limiter, &client(1), ALICE).await;
        }
        assert!(is_refused(&limiter, &client(1), ALICE).await);
        assert!(is_refused(&limiter, &client(1), Account::Entered(" alice ")).await);
        assert!(!is_refused(&limiter, &client(1), Account::Entered("bob")).await);
        assert!(!is_refused(&limiter, &client(1), Account::SignedIn("alice")).await);
        assert!(!is_refused(&limiter, &client(2), ALICE).await);
    }

    #[tokio::test]
    async fn limits_an_address_over_all_accounts() {
        let limiter = Arc::default();
        for i in 0..25 {
            fail(&limiter, &client(1), Account::Entered(&format!("user{i}"))).await;
        }
        assert!(is_refused(&limiter, &client(1), ALICE).await);
        assert!(!is_refused(&limiter, &client(2), ALICE).await);
    }

    #[tokio::test]
    async fn a_shared_address_limits_only_accounts() {
        let limiter = Arc::default();
        let proxy = ClientAddress {
            is_shared: true,
            ..client(1)
        };
        for i in 0..50 {
            fail(&limiter, &proxy, Account::Entered(&format!("user{i}"))).await;
        }
        for _ in 0..5 {
            fail(&limiter, &proxy, ALICE).await;
        }
        assert!(is_refused(&limiter, &proxy, ALICE).await);
        assert!(!is_refused(&limiter, &proxy, Account::Entered("bob")).await);
    }

    #[tokio::test]
    async fn success_resets_the_account_but_not_the_address() {
        let limiter = Arc::default();
        for _ in 0..6 {
            for _ in 0..4 {
                fail(&limiter, &client(1), ALICE).await;
            }
            assert!(!is_refused(&limiter, &client(1), ALICE).await);
        }
        fail(&limiter, &client(1), ALICE).await;
        assert!(is_refused(&limiter, &client(1), ALICE).await);
        assert!(is_refused(&limiter, &client(1), Account::Entered("bob")).await);
    }

    #[tokio::test]
    async fn parallel_requests_get_no_more_attempts() {
        let limiter: Arc<LoginLimiter> = Arc::default();
        let tasks: Vec<_> = (0..100)
            .map(|_| {
                let limiter = Arc::clone(&limiter);
                tokio::spawn(async move {
                    let attempt = limiter.start(&client(1), ALICE).await;
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    attempt.is_ok()
                })
            })
            .collect();
        let mut started = 0;
        for task in tasks {
            started += usize::from(task.await.expect("task"));
        }
        assert_eq!(started, 5);
    }

    #[tokio::test]
    async fn parallel_logins_with_the_right_password_all_work() {
        let limiter: Arc<LoginLimiter> = Arc::default();
        let tasks: Vec<_> = (0..100)
            .map(|_| {
                let limiter = Arc::clone(&limiter);
                tokio::spawn(async move {
                    let attempt = limiter.start(&client(1), ALICE).await.expect("allowed");
                    tokio::time::sleep(Duration::from_millis(1)).await;
                    attempt.succeeded();
                })
            })
            .collect();
        for task in tasks {
            task.await.expect("task");
        }
        assert!(limiter.lock().counts.is_empty());
    }

    #[test]
    fn failures_expire_one_by_one() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let keys = [Key::Account(client(1).network, 1)];
        let mut attempts = Attempts::default();
        for seconds in [0, 30, 30, 30, 30] {
            assert_eq!(attempts.start(&keys, at(seconds)), Decision::Start);
            attempts.finish(&keys, false, at(seconds));
        }
        assert_eq!(attempts.start(&keys, at(59)), Decision::Refuse);
        // Refused attempts do not count, and only the first failure is over
        assert_eq!(attempts.start(&keys, at(60)), Decision::Start);
        attempts.finish(&keys, false, at(60));
        assert_eq!(attempts.start(&keys, at(89)), Decision::Refuse);

        assert_eq!(attempts.start(&keys, at(120)), Decision::Start);
        attempts.finish(&keys, true, at(120));
        assert!(attempts.counts.is_empty() && attempts.failures.is_empty());
    }

    #[test]
    fn memory_is_bounded() {
        let now = Instant::now();
        let mut attempts = Attempts::default();
        for name in 0..=MAX_FAILURES as u64 {
            let keys = [Key::Account(client(1).network, name)];
            assert_eq!(attempts.start(&keys, now), Decision::Start);
            attempts.finish(&keys, false, now);
        }
        assert_eq!(attempts.failures.len(), MAX_FAILURES);
        assert_eq!(attempts.counts.len(), MAX_FAILURES);
    }
}
