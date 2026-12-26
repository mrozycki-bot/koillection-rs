//! The checks of an inventory on their way to the server.

use std::collections::VecDeque;

/// Whether an item is checked, by its id.
pub type Check = (String, bool);

/// Sends one check after another. Every answer holds the whole inventory, so answers in another
/// order would bring back an older state, and two changes of one item could be saved in the wrong
/// order.
#[derive(Default)]
pub struct CheckQueue {
    waiting: VecDeque<Check>,
    is_sending: bool,
}

impl CheckQueue {
    /// Adds a check. Returns `true` if the caller has to start sending.
    pub fn push(&mut self, item_id: String, checked: bool) -> bool {
        // Only the last change of an item counts
        self.waiting.retain(|(waiting, _)| *waiting != item_id);
        self.waiting.push_back((item_id, checked));
        !std::mem::replace(&mut self.is_sending, true)
    }

    /// The check to send now, `None` if everything was sent.
    pub fn next(&mut self) -> Option<Check> {
        let next = self.waiting.pop_front();
        self.is_sending = next.is_some();
        next
    }

    /// Whether the server does not have everything yet.
    pub fn is_sending(&self) -> bool {
        self.is_sending
    }

    /// Whether nothing comes after the check that is being sent.
    pub fn is_last(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Whether a newer change of this item comes later.
    pub fn is_waiting(&self, item_id: &str) -> bool {
        self.waiting.iter().any(|(waiting, _)| waiting == item_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(id: &str, checked: bool) -> Option<Check> {
        Some((id.to_string(), checked))
    }

    #[test]
    fn checks_are_sent_one_after_another() {
        let mut queue = CheckQueue::default();
        assert!(queue.push("a".into(), true));
        assert_eq!(queue.next(), check("a", true));
        assert!(queue.is_last());

        // One is on its way, so nobody else sends
        assert!(!queue.push("b".into(), true));
        assert!(!queue.push("c".into(), true));
        assert!(!queue.is_last());
        assert_eq!(queue.next(), check("b", true));
        assert_eq!(queue.next(), check("c", true));
        assert!(queue.is_sending());
        assert_eq!(queue.next(), None);
        assert!(!queue.is_sending());
        assert!(queue.push("d".into(), true));
    }

    #[test]
    fn only_the_last_change_of_an_item_is_sent() {
        let mut queue = CheckQueue::default();
        queue.push("a".into(), true);
        queue.next();
        queue.push("a".into(), false);
        queue.push("b".into(), true);
        queue.push("a".into(), true);
        assert!(queue.is_waiting("a") && !queue.is_waiting("c"));
        assert_eq!(queue.next(), check("b", true));
        assert_eq!(queue.next(), check("a", true));
        assert_eq!(queue.next(), None);
    }
}
