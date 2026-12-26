use web_sys::{File, HtmlInputElement, Url};
use yew::prelude::*;

use super::form::{use_field_errors, view_field_error};
use super::icon::Icon;
use crate::logic::format::format_bytes;

/// What can be chosen.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum DropKind {
    #[default]
    Image,
    /// A CSV file for the import.
    Csv,
    /// Images for the import.
    Zip,
}

impl DropKind {
    /// For the file picker. The system does not know a type for every file, so names count too.
    fn accept(self) -> &'static str {
        match self {
            // What the server accepts
            Self::Image => "image/png,image/jpeg,image/webp,image/avif",
            Self::Csv => ".csv,text/csv",
            Self::Zip => ".zip,application/zip",
        }
    }

    fn choose(self) -> &'static str {
        match self {
            Self::Image => "Choose image",
            Self::Csv => "Choose CSV file",
            Self::Zip => "Choose ZIP file",
        }
    }

    fn replace(self) -> &'static str {
        match self {
            Self::Image => "Replace image",
            Self::Csv => "Replace CSV file",
            Self::Zip => "Replace ZIP file",
        }
    }

    fn help(self) -> &'static str {
        match self {
            Self::Image => "Or drop a file here. JPEG, PNG, WebP or AVIF.",
            Self::Csv => "Or drop a file here. Its first row has the names of the columns.",
            Self::Zip => {
                "Or drop a file here. A column of the CSV file names the image of each row."
            }
        }
    }
}

#[derive(Properties, PartialEq)]
pub struct DropAreaProps {
    pub id: AttrValue,
    pub label: AttrValue,
    #[prop_or_default]
    pub kind: DropKind,
    #[prop_or_default]
    pub required: bool,
    /// Marks the field as optional next to its label.
    #[prop_or_default]
    pub optional: bool,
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

/// Field for a file: a button that opens the file picker, and an area to drop a file on.
#[function_component(DropArea)]
pub fn drop_area(props: &DropAreaProps) -> Html {
    let DropAreaProps { id, kind, .. } = props;
    let errors = use_field_errors();
    let input_ref = use_node_ref();
    let file = use_state(|| None::<File>);
    let preview = use_state(|| None::<String>);
    let over = use_state_eq(|| false);

    {
        let preview = preview.clone();
        let kind = *kind;
        use_effect_with((*file).clone(), move |file| {
            let url = file
                .as_ref()
                .filter(|_| kind == DropKind::Image)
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
        let accept = kind.accept();
        Callback::from(move |e: DragEvent| {
            e.prevent_default();
            over.set(false);
            let files = e.data_transfer().and_then(|data| data.files());
            let Some(files) = files.filter(|files| {
                files
                    .get(0)
                    .is_some_and(|file| accepts(accept, &file.name(), &file.type_()))
            }) else {
                return;
            };
            if let Some(input) = input_ref.cast::<HtmlInputElement>() {
                input.set_files(Some(&files));
                read_input.emit(());
            }
        })
    };

    let picture = (*preview)
        .clone()
        .map(AttrValue::from)
        .or_else(|| props.current.clone());
    let choose = if picture.is_some() || file.is_some() {
        kind.replace()
    } else {
        kind.choose()
    };

    html! {
        <div class="f">
            <div class="lb">
                <label for={id.clone()}>{ &props.label }</label>
                if props.optional {
                    <em>{" optional"}</em>
                }
            </div>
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
                        id={id.clone()}
                        class="sr"
                        type="file"
                        accept={kind.accept()}
                        required={props.required}
                        aria-describedby={errors.described_by(id, &[format!("{id}-help")])}
                        aria-invalid={errors.invalid(id)}
                        data-testid={props.test_id.clone()}
                        onchange={read_input.reform(|_: Event| ())}
                    />
                    <label class="btn sm" for={id.clone()}>{ Icon::Upload }{ choose }</label>
                    <p class="help" id={format!("{id}-help")}>
                        if let Some(ref file) = *file {
                            if *kind == DropKind::Image {
                                { format!("{} is uploaded when you save.", file.name()) }
                            } else {
                                <b>{ file.name() }</b>
                                { format!(", {}", format_bytes(file.size() as u64)) }
                            }
                        } else {
                            { kind.help() }
                        }
                    </p>
                    { props.children.clone() }
                </div>
            </div>
            { view_field_error(id, errors.get(id)) }
        </div>
    }
}

#[derive(Properties, PartialEq)]
pub struct UploadButtonProps {
    pub id: AttrValue,
    pub children: Html,
    pub onfile: Callback<File>,
    #[prop_or_default]
    pub test_id: Option<AttrValue>,
}

/// Chooses a picture that is uploaded at once, without saving a form.
#[function_component(UploadButton)]
pub fn upload_button(props: &UploadButtonProps) -> Html {
    let onchange = props.onfile.clone();
    let onchange = Callback::from(move |e: Event| {
        let input = e.target_unchecked_into::<HtmlInputElement>();
        if let Some(file) = input.files().and_then(|files| files.get(0)) {
            onchange.emit(file);
        }
        // Otherwise the same file could not be chosen again after an error
        input.set_value("");
    });
    html! {
        <span class="file">
            <input
                id={props.id.clone()}
                class="sr"
                type="file"
                accept="image/png,image/jpeg,image/webp"
                data-testid={props.test_id.clone()}
                {onchange}
            />
            <label class="btn" for={props.id.clone()}>{ Icon::Upload }{ props.children.clone() }</label>
        </span>
    }
}

/// Whether a file is in the list of an `accept` attribute, e.g. `.csv,text/csv`.
fn accepts(accept: &str, name: &str, mime_type: &str) -> bool {
    accept.split(',').any(|allowed| {
        allowed == mime_type || (allowed.starts_with('.') && name.to_lowercase().ends_with(allowed))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_files_can_be_dropped() {
        let accepts = |kind: DropKind, name, mime_type| accepts(kind.accept(), name, mime_type);
        assert!(accepts(DropKind::Image, "a.webp", "image/webp"));
        assert!(!accepts(DropKind::Image, "a.svg", "image/svg+xml"));
        assert!(!accepts(DropKind::Image, "a", ""));
        // Windows with Excel calls CSV files so
        assert!(accepts(DropKind::Csv, "A.CSV", "application/vnd.ms-excel"));
        assert!(!accepts(DropKind::Csv, "a.xls", "application/vnd.ms-excel"));
        assert!(accepts(DropKind::Zip, "a", "application/zip"));
    }
}
