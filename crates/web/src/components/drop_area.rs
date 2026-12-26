use web_sys::{File, HtmlInputElement, Url};
use yew::prelude::*;

use super::icon::Icon;

/// The images that the server accepts, for `accept`.
pub const IMAGE_TYPES: &str = "image/png,image/jpeg,image/webp,image/avif";
/// For `formats`.
pub const IMAGE_FORMATS: &str = "JPEG, PNG, WebP or AVIF";

#[derive(Properties, PartialEq)]
pub struct DropAreaProps {
    pub id: AttrValue,
    pub label: AttrValue,
    /// Types for the file picker, as in the `accept` attribute.
    pub accept: AttrValue,
    /// The same types for people.
    pub formats: AttrValue,
    /// The chosen file, `None` if the user took the choice back.
    pub onfile: Callback<Option<File>>,
    /// Address of the image that is stored now.
    #[prop_or_default]
    pub current: Option<AttrValue>,
    /// More controls, for example to delete the stored image.
    #[prop_or_default]
    pub children: Html,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

/// Field for an image: a button that opens the file picker, and an area to drop a file on.
#[function_component(DropArea)]
pub fn drop_area(props: &DropAreaProps) -> Html {
    let input_ref = use_node_ref();
    let file = use_state(|| None::<File>);
    let preview = use_state(|| None::<String>);
    let over = use_state_eq(|| false);

    {
        let preview = preview.clone();
        use_effect_with((*file).clone(), move |file| {
            let url = file
                .as_ref()
                .and_then(|file| Url::create_object_url_with_blob(file).ok());
            preview.set(url.clone());
            move || {
                if let Some(url) = url {
                    let _ = Url::revoke_object_url(&url);
                }
            }
        });
    }

    // The input holds the file in every case, so that the browser and the page agree on it.
    let read_input = {
        let input_ref = input_ref.clone();
        let file = file.clone();
        let onfile = props.onfile.clone();
        Callback::from(move |()| {
            let chosen = input_ref
                .cast::<HtmlInputElement>()
                .and_then(|input| input.files())
                .and_then(|files| files.get(0));
            file.set(chosen.clone());
            onfile.emit(chosen);
        })
    };

    let on_drag = |is_over: bool| {
        let over = over.clone();
        Callback::from(move |e: DragEvent| {
            e.prevent_default();
            over.set(is_over);
        })
    };

    let on_drop = {
        let input_ref = input_ref.clone();
        let over = over.clone();
        let read_input = read_input.clone();
        let accept = props.accept.clone();
        Callback::from(move |e: DragEvent| {
            e.prevent_default();
            over.set(false);
            let files = e.data_transfer().and_then(|data| data.files());
            let Some(files) = files.filter(|files| {
                files
                    .get(0)
                    .is_some_and(|file| accepts(&accept, &file.type_()))
            }) else {
                return;
            };
            if let Some(input) = input_ref.cast::<HtmlInputElement>() {
                input.set_files(Some(&files));
                read_input.emit(());
            }
        })
    };

    let help_id = format!("{}-help", props.id);
    let picture = (*preview)
        .clone()
        .map(AttrValue::from)
        .or_else(|| props.current.clone());
    let choose = if picture.is_some() {
        "Replace image"
    } else {
        "Choose image"
    };

    html! {
        <div class="f">
            <div class="lb"><label for={props.id.clone()}>{ &props.label }</label></div>
            <div
                class={classes!("drop", over.then_some("over"))}
                ondragover={on_drag(true)}
                ondragleave={on_drag(false)}
                ondrop={on_drop}
            >
                if let Some(picture) = picture {
                    <img class="cv" src={picture} alt="" />
                }
                <div>
                    <input
                        ref={input_ref}
                        id={props.id.clone()}
                        class="sr"
                        type="file"
                        accept={props.accept.clone()}
                        aria-describedby={help_id.clone()}
                        data-testid={props.test_id.clone()}
                        onchange={read_input.reform(|_: Event| ())}
                    />
                    <label class="btn sm" for={props.id.clone()}>{ Icon::Upload }{ choose }</label>
                    <p class="help" id={help_id}>
                        if let Some(ref file) = *file {
                            { format!("{} is uploaded when you save.", file.name()) }
                        } else {
                            { format!("Or drop a file here. {}.", props.formats) }
                        }
                    </p>
                    { props.children.clone() }
                </div>
            </div>
        </div>
    }
}

/// Whether a type is in the list of an `accept` attribute, e.g. `image/png,image/*`.
fn accepts(accept: &str, mime_type: &str) -> bool {
    accept.split(',').map(str::trim).any(|allowed| {
        allowed
            .strip_suffix('*')
            .map_or(allowed == mime_type, |start| mime_type.starts_with(start))
    })
}

#[cfg(test)]
mod tests {
    use super::accepts;

    #[test]
    fn only_listed_types_can_be_dropped() {
        assert!(accepts("image/png,image/webp", "image/webp"));
        assert!(!accepts("image/png,image/webp", "image/svg+xml"));
        assert!(accepts("image/*", "image/avif"));
        assert!(!accepts("image/*", "text/plain"));
        assert!(!accepts("image/png", ""));
    }
}
