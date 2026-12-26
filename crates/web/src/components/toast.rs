use std::rc::Rc;

use gloo_timers::callback::Timeout;
use yew::prelude::*;

const SHOWN_FOR_MS: u32 = 4_000;

/// Shows a short message at the lower edge of the window, which disappears by itself. Only for
/// confirmations that the user may miss: errors need a [`Message`](super::states::Message).
#[derive(Clone, PartialEq)]
pub struct Toaster(Callback<AttrValue>);

impl Toaster {
    pub fn show(&self, text: impl Into<AttrValue>) {
        self.0.emit(text.into());
    }
}

#[hook]
pub fn use_toaster() -> Toaster {
    use_context().expect("ToastProvider must be around the pages")
}

#[derive(Properties, PartialEq)]
pub struct ToastProviderProps {
    pub children: Html,
}

/// Is outside the pages, so that a message stays while the user goes to the next page.
#[function_component(ToastProvider)]
pub fn toast_provider(props: &ToastProviderProps) -> Html {
    let text = use_state(|| None::<Rc<AttrValue>>);
    let toaster = use_memo((), |()| {
        let text = text.clone();
        Toaster(Callback::from(move |message| {
            text.set(Some(Rc::new(message)));
        }))
    });
    {
        let text = text.clone();
        // Compares pointers, so the same text shown twice stays for the full time again.
        let shown = (*text).as_ref().map(|text| Rc::as_ptr(text) as usize);
        use_effect_with(shown, move |shown| {
            let timeout = shown.map(|_| Timeout::new(SHOWN_FOR_MS, move || text.set(None)));
            move || drop(timeout)
        });
    }

    html! {
        <ContextProvider<Toaster> context={(*toaster).clone()}>
            { props.children.clone() }
            <div class={classes!("toast", text.is_some().then_some("on"))} role="status" data-testid="toast">
                if let Some(ref text) = *text {
                    { &***text }
                }
            </div>
        </ContextProvider<Toaster>>
    }
}
