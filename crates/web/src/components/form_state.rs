//! Loading and saving shared by the edit forms and settings.

use std::cell::Cell;
use std::fmt;
use std::future::Future;
use std::ops::Deref;
use std::rc::Rc;

use super::states::{LoadError, Message, MessageKind, Outline, Skeleton};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

/// Data that a page needs before it can show its form.
#[derive(Clone, PartialEq)]
pub enum LoadState<T> {
    Loading,
    Ready(Rc<T>),
    Failed(String),
}

impl<T> From<Result<T, String>> for LoadState<T> {
    fn from(result: Result<T, String>) -> Self {
        match result {
            Ok(data) => Self::Ready(Rc::new(data)),
            Err(err) => Self::Failed(err),
        }
    }
}

/// Result of [`use_load`].
pub struct Loader<T: 'static> {
    state: UseStateHandle<LoadState<T>>,
    attempt: UseStateHandle<u32>,
}

impl<T> Loader<T> {
    /// The data once it is loaded.
    pub fn ready(&self) -> Option<&Rc<T>> {
        match &*self.state {
            LoadState::Ready(data) => Some(data),
            _ => None,
        }
    }

    /// Shows `form` only with complete data, and until then the progress or a retry button. A form
    /// with missing data could overwrite the real values.
    pub fn view(&self, form: impl FnOnce(Rc<T>) -> Html) -> Html {
        self.view_with(view_loading(), view_load_error, form)
    }

    /// The same with other content for the time until the data is there, and for an error.
    pub fn view_with(
        &self,
        loading: Html,
        view_error: impl FnOnce(&str, Callback<()>) -> Html,
        page: impl FnOnce(Rc<T>) -> Html,
    ) -> Html {
        match &*self.state {
            LoadState::Loading => loading,
            LoadState::Ready(data) => page(data.clone()),
            LoadState::Failed(err) => {
                let state = self.state.clone();
                let attempt = self.attempt.clone();
                let on_retry = Callback::from(move |()| {
                    state.set(LoadState::Loading);
                    attempt.set(*attempt + 1);
                });
                view_error(err, on_retry)
            }
        }
    }
}

pub fn view_loading() -> Html {
    html! { <Skeleton outline={Outline::Form} test_id="form-loading" /> }
}

pub fn view_load_error(err: &str, on_retry: Callback<()>) -> Html {
    html! {
        <LoadError
            text={format!("This page could not be loaded: {err}")}
            {on_retry}
            test_id="form-load-error"
            retry_test_id="form-load-retry"
        />
    }
}

/// Loads data when the page opens and again after "Try again". An answer that arrives after the
/// page was left is ignored.
///
/// `load` does not run again when properties change, so pages for different entries need a `key`.
#[hook]
pub fn use_load<T, F>(load: impl Fn() -> F + 'static) -> Loader<T>
where
    T: 'static,
    F: Future<Output = Result<T, String>> + 'static,
{
    let state = use_state(|| LoadState::Loading);
    let attempt = use_state(|| 0u32);
    {
        let state = state.clone();
        use_effect_with(*attempt, move |_| {
            let left = Rc::new(Cell::new(false));
            {
                let left = left.clone();
                let loading = load();
                spawn_local(async move {
                    let result = loading.await;
                    if !left.get() {
                        state.set(result.into());
                    }
                });
            }
            move || left.set(true)
        });
    }
    Loader { state, attempt }
}

/// Tells an async task whether its page is still open.
#[derive(Clone)]
pub struct PageOpen(Rc<Cell<bool>>);

impl PageOpen {
    pub fn get(&self) -> bool {
        self.0.get()
    }
}

/// See [`PageOpen`]. A save that ends after the user has left must not navigate away again.
#[hook]
pub fn use_page_open() -> PageOpen {
    let open = use_memo((), |()| Cell::new(true));
    {
        let open = open.clone();
        use_effect_with((), move |()| move || open.set(false));
    }
    PageOpen(open)
}

/// State that async tasks can edit: an edit always applies to the current value, not to a copy from
/// the time when the task started.
pub struct Edited<T: Clone + 'static>(UseReducerHandle<Current<T>>);

pub struct Current<T>(T);

type Edit<T> = Box<dyn FnOnce(&mut T)>;

impl<T: Clone + 'static> Reducible for Current<T> {
    type Action = Edit<T>;

    fn reduce(self: Rc<Self>, edit: Edit<T>) -> Rc<Self> {
        let mut next = self.0.clone();
        edit(&mut next);
        Rc::new(Self(next))
    }
}

impl<T: Clone + 'static> Edited<T> {
    pub fn edit(&self, edit: impl FnOnce(&mut T) + 'static) {
        self.0.dispatch(Box::new(edit));
    }
}

impl<T: Clone + 'static> Clone for Edited<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Clone + PartialEq + 'static> PartialEq for Edited<T> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl<T: Clone + 'static> Deref for Edited<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0 .0
    }
}

/// See [`Edited`].
#[hook]
pub fn use_edited<T>(init: impl FnOnce() -> T) -> Edited<T>
where
    T: Clone + 'static,
{
    Edited(use_reducer(|| Current(init())))
}

/// The list, or an empty one with a warning if it could not be loaded. For lists that only offer
/// values to choose from: the form keeps the current value without them.
pub fn list_or_warning<T>(
    result: Result<Vec<T>, String>,
    name: &str,
    warnings: &mut Vec<String>,
) -> Vec<T> {
    result.unwrap_or_else(|err| {
        warnings.push(format!("The list of {name} could not be loaded: {err}"));
        Vec::new()
    })
}

pub fn view_warnings(warnings: &[String]) -> Html {
    html! {
        { for warnings.iter().map(|warning| html! {
            <Message kind={MessageKind::Warning} test_id="form-warning">{ warning }</Message>
        }) }
    }
}

/// Option for the current value of a `<select>` whose list does not contain it. Without it the
/// browser would show another value than the one in the form.
pub fn unlisted_option<'a, V: PartialEq + fmt::Display + ?Sized + 'a>(
    current: &V,
    mut listed: impl Iterator<Item = &'a V>,
    label: &str,
) -> Html {
    let value = current.to_string();
    if value.is_empty() || listed.any(|v| v == current) {
        return Html::default();
    }
    html! { <option {value} selected=true>{ label }</option> }
}

/// Label of [`unlisted_option`] for an entry whose name is unknown.
pub const UNLISTED_ENTRY: &str = "Current value (not in the list)";

/// Error for an entry that was saved while the upload of its image failed.
pub fn image_error(kind: &str, err: &str) -> String {
    format!("The {kind} was saved, but its image was not: {err}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_list_is_empty_and_warns() {
        let mut warnings = Vec::new();
        assert_eq!(list_or_warning(Ok(vec![1]), "tags", &mut warnings), [1]);
        assert!(warnings.is_empty());

        let failed = list_or_warning::<i32>(Err("Timeout".to_string()), "tags", &mut warnings);
        assert!(failed.is_empty());
        assert_eq!(warnings, ["The list of tags could not be loaded: Timeout"]);
    }

    #[test]
    fn edits_apply_to_the_current_value() {
        let current = Rc::new(Current(vec![1]));
        let current = current.reduce(Box::new(|list| list.push(2)));
        let current = current.reduce(Box::new(|list| list.push(3)));
        assert_eq!(current.0, [1, 2, 3]);
    }
}
