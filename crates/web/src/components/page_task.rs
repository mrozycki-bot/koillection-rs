//! Loading in effects.

use std::cell::Cell;
use std::future::Future;
use std::rc::Rc;

use wasm_bindgen_futures::spawn_local;

use crate::logic::cancel::unless_cancelled;

/// Starts `task` and returns the cleanup of the effect, which ends it. So an answer that arrives
/// after the page was left, or after its filters changed, never replaces newer data.
pub fn spawn_page_task(task: impl Future<Output = ()> + 'static) -> impl FnOnce() + 'static {
    let cancelled = Rc::new(Cell::new(false));
    spawn_local(unless_cancelled(cancelled.clone(), task));
    move || cancelled.set(true)
}
