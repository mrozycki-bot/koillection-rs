//! Ending async work whose result nobody needs anymore.

use std::cell::Cell;
use std::future::{poll_fn, Future};
use std::pin::pin;
use std::rc::Rc;
use std::task::Poll;

/// Runs `task` until it is done or `cancelled` is set. A cancelled task never continues after the
/// `.await` that it is waiting at, so it cannot overwrite newer data.
pub async fn unless_cancelled(cancelled: Rc<Cell<bool>>, task: impl Future<Output = ()>) {
    let mut task = pin!(task);
    poll_fn(|cx| {
        if cancelled.get() {
            Poll::Ready(())
        } else {
            task.as_mut().poll(cx)
        }
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::{Context, Waker};

    /// Polls a task twice whose answer arrives in between. Returns whether it used the answer.
    fn answer_is_used(cancel: bool) -> bool {
        let cancelled = Rc::new(Cell::new(false));
        let answered = Cell::new(false);
        let used = Cell::new(false);
        {
            let mut task = pin!(unless_cancelled(cancelled.clone(), async {
                poll_fn(|_| match answered.get() {
                    true => Poll::Ready(()),
                    false => Poll::Pending,
                })
                .await;
                used.set(true);
            }));
            let mut cx = Context::from_waker(Waker::noop());
            assert!(task.as_mut().poll(&mut cx).is_pending());
            answered.set(true);
            cancelled.set(cancel);
            assert!(task.as_mut().poll(&mut cx).is_ready());
        }
        used.get()
    }

    #[test]
    fn only_a_cancelled_task_ignores_its_answer() {
        assert!(answer_is_used(false));
        assert!(!answer_is_used(true));
    }
}
