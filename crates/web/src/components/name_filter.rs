use gloo_timers::future::TimeoutFuture;
use web_sys::HtmlInputElement;
use yew::prelude::*;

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

    pub fn view(&self) -> Html {
        let oninput = {
            let typed = self.typed.clone();
            Callback::from(move |e: InputEvent| {
                let input: HtmlInputElement = e.target_unchecked_into();
                typed.set(input.value());
            })
        };
        html! {
            <div class="form-group" style="max-width:360px;">
                <input
                    type="search"
                    placeholder="Filter by name"
                    aria-label="Filter by name"
                    data-testid="name-filter"
                    value={(*self.typed).clone()}
                    {oninput}
                />
            </div>
        }
    }
}

pub fn view_no_match() -> Html {
    html! {
        <div class="empty-state" role="status" data-testid="name-filter-empty">
            {"No entries match the filter."}
        </div>
    }
}
