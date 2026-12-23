use std::cell::Cell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use wasm_bindgen_futures::spawn_local;
use web_sys::{HtmlDialogElement, HtmlElement};
use yew::prelude::*;

type ResultFuture<T> = Pin<Box<dyn Future<Output = Result<T, String>>>>;

/// A question for [`ConfirmDialog`] and what to do if the user agrees.
#[derive(Clone)]
pub struct ConfirmRequest {
    title: String,
    warning: String,
    confirm_label: &'static str,
    action: Rc<dyn Fn() -> ResultFuture<()>>,
    count: Option<Rc<dyn Fn() -> ResultFuture<String>>>,
}

impl ConfirmRequest {
    /// The dialog stays open and shows the error if `action` fails.
    pub fn new<F>(
        title: impl Into<String>,
        warning: impl Into<String>,
        confirm_label: &'static str,
        action: impl Fn() -> F + 'static,
    ) -> Self
    where
        F: Future<Output = Result<(), String>> + 'static,
    {
        Self {
            title: title.into(),
            warning: warning.into(),
            confirm_label,
            action: Rc::new(move || Box::pin(action())),
            count: None,
        }
    }

    /// Asks `Delete {kind} "{name}"?`.
    pub fn delete<F>(
        kind: &str,
        name: &str,
        warning: impl Into<String>,
        action: impl Fn() -> F + 'static,
    ) -> Self
    where
        F: Future<Output = Result<(), String>> + 'static,
    {
        Self::new(
            format!("Delete {kind} \"{name}\"?"),
            warning,
            "Delete",
            action,
        )
    }

    /// Replaces the general warning with the text from `count` once it is loaded.
    pub fn with_count<F>(mut self, count: impl Fn() -> F + 'static) -> Self
    where
        F: Future<Output = Result<String, String>> + 'static,
    {
        self.count = Some(Rc::new(move || Box::pin(count())));
        self
    }
}

impl PartialEq for ConfirmRequest {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.action, &other.action)
    }
}

#[derive(Properties, PartialEq)]
pub struct ConfirmDialogProps {
    /// The dialog is open while this holds a request, and resets it to `None` to close.
    pub request: UseStateHandle<Option<ConfirmRequest>>,
}

/// Modal question before an action that cannot be undone.
#[function_component(ConfirmDialog)]
pub fn confirm_dialog(props: &ConfirmDialogProps) -> Html {
    let dialog_ref = use_node_ref();
    let cancel_ref = use_node_ref();
    let running = use_state(|| false);
    // Unlike `running`, this changes at once, so a second click before the next render sees it.
    let running_now = use_mut_ref(|| false);
    let error = use_state(|| None::<String>);
    let count = use_state(|| None::<Result<String, String>>);

    {
        let dialog_ref = dialog_ref.clone();
        let cancel_ref = cancel_ref.clone();
        let error = error.clone();
        let count = count.clone();
        use_effect_with((*props.request).clone(), move |request| {
            error.set(None);
            count.set(None);
            let outdated = Rc::new(Cell::new(false));
            if let Some(dialog) = dialog_ref.cast::<HtmlDialogElement>() {
                if request.is_none() {
                    // Closing, unlike removing the element, gives the focus back to the button.
                    dialog.close();
                } else if !dialog.open() {
                    let _ = dialog.show_modal();
                    if let Some(cancel) = cancel_ref.cast::<HtmlElement>() {
                        let _ = cancel.focus();
                    }
                }
            }
            if let Some(load) = request.as_ref().and_then(|r| r.count.clone()) {
                let outdated = outdated.clone();
                spawn_local(async move {
                    let result = load().await;
                    if !outdated.get() {
                        count.set(Some(result));
                    }
                });
            }
            move || outdated.set(true)
        });
    }

    let dismiss = {
        let request = props.request.clone();
        let running_now = running_now.clone();
        Callback::from(move |()| {
            if !*running_now.borrow() {
                request.set(None);
            }
        })
    };

    let on_escape = {
        let dismiss = dismiss.clone();
        Callback::from(move |e: Event| {
            e.prevent_default();
            dismiss.emit(());
        })
    };

    // Browsers may close the dialog on a repeated Escape even if `cancel` was prevented.
    let on_close = {
        let request = props.request.clone();
        let running_now = running_now.clone();
        let dialog_ref = dialog_ref.clone();
        Callback::from(move |_: Event| {
            let Some(dialog) = dialog_ref.cast::<HtmlDialogElement>() else {
                return;
            };
            if request.is_none() || dialog.open() {
                return;
            }
            if *running_now.borrow() {
                let _ = dialog.show_modal();
            } else {
                request.set(None);
            }
        })
    };

    // The content fills the whole dialog, so only clicks outside have the dialog as their target.
    let on_dialog_click = {
        let dismiss = dismiss.clone();
        Callback::from(move |e: MouseEvent| {
            let outside = e.target_dyn_into::<HtmlDialogElement>().is_some();
            if outside && !is_repeated_click(&e) {
                dismiss.emit(());
            }
        })
    };

    let on_confirm = {
        let request = props.request.clone();
        let running = running.clone();
        let error = error.clone();
        Callback::from(move |e: MouseEvent| {
            let Some(action) = request.as_ref().map(|r| r.action.clone()) else {
                return;
            };
            if is_repeated_click(&e) || running_now.replace(true) {
                return;
            }
            running.set(true);
            error.set(None);
            let request = request.clone();
            let running = running.clone();
            let running_now = running_now.clone();
            let error = error.clone();
            spawn_local(async move {
                let result = action().await;
                running_now.replace(false);
                running.set(false);
                match result {
                    Ok(()) => request.set(None),
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    html! {
        <dialog
            ref={dialog_ref}
            class="confirm-dialog"
            aria-labelledby="confirm-dialog-title"
            aria-describedby="confirm-dialog-message"
            data-testid="confirm-dialog"
            oncancel={on_escape}
            onclose={on_close}
            onclick={on_dialog_click}
        >
            if let Some(ref request) = *props.request {
                <div class="confirm-dialog-body">
                    <h3 id="confirm-dialog-title">{ &request.title }</h3>
                    <div id="confirm-dialog-message" data-testid="confirm-dialog-message">
                        if let Some(Ok(ref text)) = *count {
                            <p>{ text }</p>
                        } else if !request.warning.is_empty() {
                            <p>{ &request.warning }</p>
                        }
                        if let Some(Err(_)) = *count {
                            <p>{"The contents could not be counted."}</p>
                        }
                        <p>{"This cannot be undone."}</p>
                    </div>
                    if let Some(ref err) = *error {
                        <div class="alert-error" role="alert" data-testid="confirm-dialog-error">{ err }</div>
                    }
                    <div class="form-actions">
                        <button
                            ref={cancel_ref}
                            type="button"
                            class="btn btn-secondary"
                            disabled={*running}
                            data-testid="confirm-dialog-cancel"
                            onclick={dismiss.reform(|_: MouseEvent| ())}
                        >
                            {"Cancel"}
                        </button>
                        <button
                            type="button"
                            class="btn btn-danger"
                            disabled={*running}
                            data-testid="confirm-dialog-confirm"
                            onclick={on_confirm}
                        >
                            { if *running { "Please wait..." } else { request.confirm_label } }
                        </button>
                    </div>
                </div>
            }
        </dialog>
    }
}

/// True for the second click of a double click, for example on the button that opened the dialog.
fn is_repeated_click(e: &MouseEvent) -> bool {
    e.detail() > 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delete_request_names_what_is_deleted() {
        let request = ConfirmRequest::delete("album", "Shelfies", "", || async { Ok(()) });
        assert_eq!(request.title, "Delete album \"Shelfies\"?");
        assert_eq!(request.confirm_label, "Delete");
    }

    #[test]
    fn requests_are_equal_only_to_their_clones() {
        let new = || ConfirmRequest::new("Title", "Warning", "OK", || async { Ok(()) });
        let request = new();
        assert!(request == request.clone());
        assert!(request != new());
    }
}
