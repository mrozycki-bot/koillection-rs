use std::cell::RefCell;

use wasm_bindgen::closure::Closure;
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, MutationObserver, MutationObserverInit};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::router::Route;

thread_local! {
    /// The page that was shown last. Each page has its own layout, which cannot remember it.
    static LAST_PAGE: RefCell<Option<Route>> = const { RefCell::new(None) };
}

/// Starts a new page at its top, and moves the focus to its title. So screen readers read the
/// title, and Tab continues there. The browser does both only when it loads a page itself.
#[hook]
pub fn use_page_change(main: &NodeRef) {
    let route = use_route::<Route>();
    let main = main.clone();
    use_effect_with(route, move |route| {
        let before = LAST_PAGE.replace(route.clone());
        let waiting = (before.is_some() && before != *route)
            .then(|| main.cast::<HtmlElement>())
            .flatten()
            .and_then(|main| {
                gloo_utils::window().scroll_to_with_x_and_y(0.0, 0.0);
                focus(&main);
                if focus_title(&main) {
                    None
                } else {
                    Some(TitleWatcher::new(main))
                }
            });
        move || drop(waiting)
    });
}

fn focus(element: &HtmlElement) {
    // Titles and the main area get the focus only from here, not with Tab
    let _ = element.set_attribute("tabindex", "-1");
    let _ = element.focus();
}

fn focus_title(main: &HtmlElement) -> bool {
    let title = main.query_selector("h1").ok().flatten();
    let Some(title) = title.and_then(|title| title.dyn_into::<HtmlElement>().ok()) else {
        return false;
    };
    focus(&title);
    true
}

/// Waits for the title of a page that first loads its entry.
struct TitleWatcher {
    observer: Option<MutationObserver>,
    _callback: Closure<dyn FnMut(js_sys::Array, MutationObserver)>,
}

impl TitleWatcher {
    fn new(main: HtmlElement) -> Self {
        let target = main.clone();
        let callback = Closure::new(move |_: js_sys::Array, observer: MutationObserver| {
            let active = gloo_utils::document().active_element();
            // The user may have moved on in the meantime
            let has_focus = active.as_ref() == Some(main.as_ref());
            if !has_focus || focus_title(&main) {
                observer.disconnect();
            }
        });
        let observer = MutationObserver::new(callback.as_ref().unchecked_ref()).ok();
        if let Some(observer) = &observer {
            let options = MutationObserverInit::new();
            options.set_child_list(true);
            options.set_subtree(true);
            let _ = observer.observe_with_options(&target, &options);
        }
        Self {
            observer,
            _callback: callback,
        }
    }
}

impl Drop for TitleWatcher {
    fn drop(&mut self) {
        if let Some(observer) = &self.observer {
            observer.disconnect();
        }
    }
}
