use gloo_events::EventListener;
use yew::prelude::*;

/// Whether the window matches a media query, also after it has changed.
#[hook]
pub fn use_media_query(query: &'static str) -> bool {
    let list = use_memo((), |()| {
        gloo_utils::window().match_media(query).ok().flatten()
    });
    let matches = use_state_eq(|| list.as_ref().as_ref().is_some_and(|list| list.matches()));
    {
        let matches = matches.clone();
        use_effect_with((), move |()| {
            let listener = list.as_ref().clone().map(|list| {
                let target = list.clone();
                EventListener::new(&target, "change", move |_| matches.set(list.matches()))
            });
            move || drop(listener)
        });
    }
    *matches
}
