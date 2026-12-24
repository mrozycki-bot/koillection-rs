//! When the exports that wait in the worker start.

use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

/// Constant edits cannot postpone an automatic export for longer than this, or than twice the
/// delay if that is more.
const MAX_WAIT: Duration = Duration::from_secs(10 * 60);

/// An automatic export starts when nothing has changed for `delay`, but does not wait without end.
fn automatic_start(first_change: Instant, last_change: Instant, delay: Duration) -> Instant {
    (last_change + delay).min(first_change + MAX_WAIT.max(delay * 2))
}

/// The next export of one user.
struct WaitingExport {
    first_change: Instant,
    last_change: Instant,
    delay: Duration,
    /// Requested by the user, so it does not wait for further changes.
    manual: bool,
}

/// The next exports by user. An export leaves this list when it starts, so later changes lead to
/// another one.
#[derive(Default)]
pub struct WaitingExports(HashMap<String, WaitingExport>);

impl WaitingExports {
    pub fn content_changed(&mut self, owner_id: String, delay: Duration, now: Instant) {
        let export = self.0.entry(owner_id).or_insert(WaitingExport {
            first_change: now,
            last_change: now,
            delay,
            manual: false,
        });
        export.last_change = now;
        export.delay = delay;
    }

    pub fn manual_requested(&mut self, owner_id: String, now: Instant) {
        self.0
            .entry(owner_id)
            .or_insert(WaitingExport {
                first_change: now,
                last_change: now,
                delay: Duration::ZERO,
                manual: true,
            })
            .manual = true;
    }

    /// The users whose export should start now.
    pub fn due(&self, now: Instant) -> Vec<String> {
        self.0
            .iter()
            .filter(|(_, export)| {
                export.manual
                    || automatic_start(export.first_change, export.last_change, export.delay) <= now
            })
            .map(|(owner_id, _)| owner_id.clone())
            .collect()
    }

    pub fn remove(&mut self, owner_id: &str) {
        self.0.remove(owner_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn an_automatic_export_waits_for_a_pause_but_not_without_end() {
        let first = Instant::now();
        for (last_change, delay, start) in [
            (0, 30, 30),
            (100, 30, 130),
            (569, 30, 599),
            (571, 30, 600),
            (5000, 30, 600),
            // Twice the delay is more than 10 minutes
            (0, 3600, 3600),
            (3000, 3600, 6600),
            (7000, 3600, 7200),
        ] {
            assert_eq!(
                automatic_start(first, first + secs(last_change), secs(delay)) - first,
                secs(start),
                "last change after {last_change} s, delay {delay} s"
            );
        }
    }

    #[test]
    fn constant_edits_do_not_postpone_an_export_forever() {
        let start = Instant::now();
        let mut waiting = WaitingExports::default();
        let mut exports = Vec::new();
        for second in (0..=1500).step_by(3) {
            let now = start + secs(second);
            waiting.content_changed("alice".to_string(), secs(5), now);
            for owner_id in waiting.due(now) {
                waiting.remove(&owner_id);
                exports.push(second);
            }
        }
        // The change after an export begins a new waiting time
        assert_eq!(exports, [600, 1203]);
    }

    #[test]
    fn edits_do_not_postpone_a_manual_export() {
        let now = Instant::now();
        let mut waiting = WaitingExports::default();
        waiting.manual_requested("alice".to_string(), now);
        waiting.content_changed("alice".to_string(), secs(30), now);
        assert_eq!(waiting.due(now), ["alice"]);

        // A request also ends the waiting time of earlier edits, but only for this user
        waiting.content_changed("bob".to_string(), secs(30), now);
        waiting.content_changed("carol".to_string(), secs(30), now);
        waiting.manual_requested("bob".to_string(), now);
        waiting.remove("alice");
        assert_eq!(waiting.due(now), ["bob"]);

        // The request counts for one export
        waiting.remove("bob");
        waiting.content_changed("bob".to_string(), secs(30), now);
        assert!(waiting.due(now).is_empty());
    }
}
