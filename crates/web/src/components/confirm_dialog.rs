use std::cell::Cell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use super::button::{Button, ButtonKind};
use super::dialog::{is_repeated_click, Dialog};
use super::states::{Message, MessageKind};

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
    let cancel_ref = use_node_ref();
    let running = use_state(|| false);
    // Unlike `running`, this changes at once, so a second click before the next render sees it.
    let running_now = use_mut_ref(|| false);
    let error = use_state(|| None::<String>);
    let count = use_state(|| None::<Result<String, String>>);

    {
        let error = error.clone();
        let count = count.clone();
        use_effect_with((*props.request).clone(), move |request| {
            error.set(None);
            count.set(None);
            let outdated = Rc::new(Cell::new(false));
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

    let title = props.request.as_ref().map(|request| request.title.clone());
    html! {
        <Dialog
            id="confirm-dialog"
            open={props.request.is_some()}
            title={title.unwrap_or_default()}
            on_close={dismiss.clone()}
            locked={*running}
            focus={cancel_ref.clone()}
            describedby="confirm-dialog-message"
            test_id="confirm-dialog"
        >
            if let Some(ref request) = *props.request {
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
                    <Message kind={MessageKind::Error} test_id="confirm-dialog-error">{ err }</Message>
                }
                <div class="act">
                    <Button
                        node_ref={cancel_ref}
                        disabled={*running}
                        onclick={dismiss.reform(|_: MouseEvent| ())}
                        test_id="confirm-dialog-cancel"
                    >
                        {"Cancel"}
                    </Button>
                    <Button
                        kind={ButtonKind::Delete}
                        busy={*running}
                        onclick={on_confirm}
                        test_id="confirm-dialog-confirm"
                    >
                        { if *running { "Please wait..." } else { request.confirm_label } }
                    </Button>
                </div>
            }
        </Dialog>
    }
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
