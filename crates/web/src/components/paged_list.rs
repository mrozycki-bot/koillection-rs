//! Lists that are loaded in pages: with "Load more" or with page numbers.

use std::cell::{Ref, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::components::form_state::LoadState;
use crate::components::page_task::spawn_page_task;
use crate::components::states::{LoadError, Outline, Skeleton};
use crate::logic::format::format_count;
use crate::logic::paging::{last_page, page_numbers, Entry, Page, PagedList, Ticket};

type PageFuture<T> = Pin<Box<dyn Future<Output = Result<Page<T>, String>>>>;
type FetchPage<T> = Rc<dyn Fn(usize) -> PageFuture<T>>;

fn boxed<T, F>(fetch: impl Fn(usize) -> F + 'static) -> FetchPage<T>
where
    F: Future<Output = Result<Page<T>, String>> + 'static,
{
    Rc::new(move |page| Box::pin(fetch(page)))
}

/// A [`PagedList`] of a component. Kept outside of the Yew state, so that a second click sees the
/// effect of the first one at once.
pub struct UsePagedList<T: 'static> {
    list: Rc<RefCell<PagedList<T>>>,
    fetch: Rc<RefCell<Option<FetchPage<T>>>>,
    update: UseForceUpdateHandle,
}

impl<T> Clone for UsePagedList<T> {
    fn clone(&self) -> Self {
        Self {
            list: self.list.clone(),
            fetch: self.fetch.clone(),
            update: self.update.clone(),
        }
    }
}

#[hook]
pub fn use_paged_list<T>() -> UsePagedList<T>
where
    T: 'static,
{
    UsePagedList {
        list: use_mut_ref(PagedList::default),
        fetch: use_mut_ref(|| None),
        update: use_force_update(),
    }
}

impl<T: Entry> UsePagedList<T> {
    /// Loads the first page and uses `fetch` for the others too. Replaces what was loaded before.
    pub async fn load<F>(&self, fetch: impl Fn(usize) -> F + 'static)
    where
        F: Future<Output = Result<Page<T>, String>> + 'static,
    {
        self.fetch.replace(Some(boxed(fetch)));
        let ticket = self.list.borrow_mut().restart();
        self.run(ticket).await;
    }

    /// Like [`load`](Self::load), but the old entries stay until the new first page is there.
    pub async fn replace<F>(&self, fetch: impl Fn(usize) -> F + 'static)
    where
        F: Future<Output = Result<Page<T>, String>> + 'static,
    {
        let fetch = boxed(fetch);
        let first = fetch(1).await;
        self.fetch.replace(Some(fetch));
        let ticket = self.list.borrow_mut().restart();
        self.list.borrow_mut().finish(ticket, first);
        self.update.force_update();
    }

    /// Like [`load`](Self::load) with a first page that is already there.
    pub fn start_with<F>(&self, first: Page<T>, fetch: impl Fn(usize) -> F + 'static)
    where
        F: Future<Output = Result<Page<T>, String>> + 'static,
    {
        self.fetch.replace(Some(boxed(fetch)));
        let ticket = self.list.borrow_mut().restart();
        self.list.borrow_mut().finish(ticket, Ok(first));
        self.update.force_update();
    }

    fn load_more(&self) {
        let ticket = self.list.borrow_mut().request_more();
        if let Some(ticket) = ticket {
            let this = self.clone();
            spawn_local(async move { this.run(ticket).await });
        }
    }

    async fn run(&self, ticket: Ticket) {
        self.update.force_update();
        let fetch = self.fetch.borrow().clone();
        if let Some(fetch) = fetch {
            let result = fetch(ticket.page()).await;
            self.list.borrow_mut().finish(ticket, result);
            self.update.force_update();
        }
    }

    pub fn list(&self) -> Ref<'_, PagedList<T>> {
        self.list.borrow()
    }

    /// Shows the progress, an error with "Try again", `empty`, or the entries with "Load more".
    /// `name` is what the entries are called, e.g. `items`.
    pub fn view(&self, name: &str, empty: Html, entries: impl FnOnce(&[T]) -> Html) -> Html {
        let list = self.list();
        let on_load = {
            let this = self.clone();
            Callback::from(move |()| this.load_more())
        };
        if list.is_known_empty() {
            return empty;
        }
        if list.entries().is_empty() {
            return match list.error() {
                Some(err) => view_list_error(name, err, Some(on_load)),
                None => view_list_loading(name),
            };
        }
        html! {
            <>
                { entries(list.entries()) }
                if let Some(progress) = list.progress_text() {
                    <div class="load-more">
                        if let Some(err) = list.error() {
                            { view_list_error(name, err, None) }
                        }
                        <span role="status" data-testid={test_id(name, "shown")}>{ progress }</span>
                        if list.has_more() {
                            <button
                                type="button"
                                class="btn btn-secondary"
                                data-testid={test_id(name, "load-more")}
                                aria-label={format!("Load more {name}")}
                                disabled={list.is_loading()}
                                onclick={on_load.reform(|_: MouseEvent| ())}
                            >
                                { if list.is_loading() { "Loading..." } else { "Load more" } }
                            </button>
                        }
                    </div>
                }
            </>
        }
    }
}

/// A list of which one page is shown at a time.
pub struct NumberedList<T: 'static> {
    page: usize,
    page_size: usize,
    state: UseStateHandle<LoadState<Page<T>>>,
    on_page: Callback<usize>,
    on_reload: Callback<()>,
}

/// Loads a page of a list, and page 1 whenever `filters` change.
#[hook]
pub fn use_numbered_list<T, D, F>(
    filters: D,
    page_size: usize,
    fetch: impl Fn(D, usize) -> F + 'static,
) -> NumberedList<T>
where
    T: 'static,
    D: Clone + PartialEq + 'static,
    F: Future<Output = Result<Page<T>, String>> + 'static,
{
    // With the filters that it was chosen for
    let chosen = use_state(|| (filters.clone(), 1));
    let page = if chosen.0 == filters { chosen.1 } else { 1 };
    let on_page = {
        let filters = filters.clone();
        Callback::from(move |page| chosen.set((filters.clone(), page)))
    };
    use_numbered_list_at(filters, page, page_size, on_page.clone(), on_page, fetch)
}

/// Loads a list as a whole.
#[hook]
pub fn use_whole_list<T, F>(fetch: impl Fn() -> F + 'static) -> NumberedList<T>
where
    T: 'static,
    F: Future<Output = Result<Vec<T>, String>> + 'static,
{
    use_numbered_list((), usize::MAX, move |(), _| {
        let loading = fetch();
        async move { Ok(Page::whole(loading.await?)) }
    })
}

/// Like [`use_numbered_list`], but the caller keeps the number of the page, for example in the
/// address. `on_page` is called when the user chooses a page, and `on_last_page` with the last page
/// when `page` does not exist.
#[hook]
pub fn use_numbered_list_at<T, D, F>(
    filters: D,
    page: usize,
    page_size: usize,
    on_page: Callback<usize>,
    on_last_page: Callback<usize>,
    fetch: impl Fn(D, usize) -> F + 'static,
) -> NumberedList<T>
where
    T: 'static,
    D: Clone + PartialEq + 'static,
    F: Future<Output = Result<Page<T>, String>> + 'static,
{
    let state = use_state(|| LoadState::Loading);
    let reload = use_state(|| 0u32);
    let last_reload = use_mut_ref(|| 0u32);
    {
        let state = state.clone();
        use_effect_with((filters, page, *reload), move |(filters, page, reload)| {
            let page = *page;
            // The same page again keeps its entries, and with them the focus, until the answer
            let is_reload = last_reload.replace(*reload) != *reload;
            if !(is_reload && matches!(*state, LoadState::Ready(_))) {
                state.set(LoadState::Loading);
            }
            let loading = fetch(filters.clone(), page);
            spawn_page_task(async move {
                let result = loading.await;
                if let Ok(loaded) = &result {
                    // The page is gone, for example because its only entry was deleted
                    let last = last_page(loaded.total, page_size);
                    if page > last {
                        on_last_page.emit(last);
                        return;
                    }
                }
                state.set(result.into());
            })
        });
    }
    NumberedList {
        page,
        page_size,
        state,
        on_page,
        on_reload: Callback::from(move |()| reload.set(*reload + 1)),
    }
}

impl<T> NumberedList<T> {
    /// Loads the current page again.
    pub fn on_reload(&self) -> Callback<()> {
        self.on_reload.clone()
    }

    /// Number of entries on all pages once it is known.
    pub fn total(&self) -> Option<usize> {
        match &*self.state {
            LoadState::Ready(page) => Some(page.total),
            _ => None,
        }
    }

    /// Shows the progress, an error with "Try again", `empty`, or the entries with page numbers.
    pub fn view(&self, name: &str, empty: Html, entries: impl FnOnce(&[T]) -> Html) -> Html {
        match &*self.state {
            LoadState::Loading => view_list_loading(name),
            LoadState::Failed(err) => view_list_error(name, err, Some(self.on_reload())),
            LoadState::Ready(page) if page.total == 0 => empty,
            LoadState::Ready(page) => html! {
                <>
                    { entries(&page.entries) }
                    { self.view_page_numbers(page.total) }
                </>
            },
        }
    }

    fn view_page_numbers(&self, total: usize) -> Html {
        let last = last_page(total, self.page_size);
        if last == 1 {
            return Html::default();
        }
        let button = |page: usize, label: String, name: String, test_id: String, disabled: bool| {
            let current = page == self.page && !disabled;
            html! {
                <button
                    type="button"
                    class={classes!("btn", "btn-sm", if current { "btn-primary" } else { "btn-secondary" })}
                    aria-label={name}
                    aria-current={current.then_some("page")}
                    data-testid={test_id}
                    {disabled}
                    onclick={self.on_page.reform(move |_: MouseEvent| page)}
                >
                    { label }
                </button>
            }
        };
        let (first, end) = (self.page == 1, self.page == last);
        html! {
            <nav class="pagination" aria-label="Pages" data-testid="pagination">
                { button(self.page.max(2) - 1, "‹".into(), "Previous page".into(), "page-previous".into(), first) }
                { for page_numbers(self.page, last).into_iter().map(|number| match number {
                    Some(n) => button(n, n.to_string(), format!("Page {n}"), format!("page-{n}"), false),
                    None => html! { <span>{"…"}</span> },
                }) }
                { button(self.page + 1, "›".into(), "Next page".into(), "page-next".into(), end) }
            </nav>
        }
    }
}

/// A heading with the number of entries once it is known, e.g. `Tags (1,240)`.
pub fn title_with_count(title: &str, total: Option<usize>) -> String {
    match total {
        Some(total) => format!("{title} ({})", format_count(total)),
        None => title.to_string(),
    }
}

fn test_id(name: &str, part: &str) -> String {
    format!("{}-{part}", name.replace(' ', "-"))
}

fn view_list_loading(name: &str) -> Html {
    html! { <Skeleton outline={Outline::Table} label={format!("Loading {name}...")} /> }
}

fn view_list_error(name: &str, err: &str, on_retry: Option<Callback<()>>) -> Html {
    html! {
        <LoadError
            text={format!("The list of {name} could not be loaded: {err}")}
            {on_retry}
            test_id={test_id(name, "load-error")}
            retry_test_id={test_id(name, "retry")}
        />
    }
}
