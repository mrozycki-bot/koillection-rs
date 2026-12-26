use gloo_timers::future::TimeoutFuture;
use web_sys::HtmlInputElement;
use yew::prelude::*;

use crate::components::icon::Icon;
use crate::components::page_task::spawn_page_task;

const PAUSE_MS: u32 = 300;

/// The field that filters the entries of a page by name.
pub struct NameFilter {
    typed: UseStateHandle<String>,
    applied: UseStateHandle<String>,
}

#[hook]
pub fn use_name_filter() -> NameFilter {
    let typed = use_state_eq(String::new);
    let applied = use_state_eq(String::new);
    {
        let applied = applied.clone();
        use_effect_with(typed.trim().to_string(), move |text| {
            let text = text.clone();
            spawn_page_task(async move {
                TimeoutFuture::new(PAUSE_MS).await;
                applied.set(text);
            })
        });
    }
    NameFilter { typed, applied }
}

impl NameFilter {
    /// What is in the field.
    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// The same after a short pause in typing, for filters that ask the server.
    pub fn applied(&self) -> &str {
        &self.applied
    }

    /// `placeholder` says what is filtered, e.g. `Filter this collection`.
    pub fn view(&self, placeholder: &'static str) -> Html {
        self.view_with_test_id(placeholder, "name-filter")
    }

    pub fn view_with_test_id(&self, placeholder: &'static str, test_id: &'static str) -> Html {
        let oninput = {
            let typed = self.typed.clone();
            Callback::from(move |e: InputEvent| {
                let input: HtmlInputElement = e.target_unchecked_into();
                typed.set(input.value());
            })
        };
        html! {
            <label class="find">
                { Icon::Search }
                <input
                    type="search"
                    {placeholder}
                    aria-label="Filter by name"
                    data-testid={test_id}
                    value={(*self.typed).clone()}
                    {oninput}
                />
            </label>
        }
    }
}

pub fn view_no_match() -> Html {
    html! {
        <p class="no-match" role="status" data-testid="name-filter-empty">
            {"No entries match the filter."}
        </p>
    }
}
