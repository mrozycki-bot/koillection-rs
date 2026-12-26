use koillection_shared::ScraperDto;
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement};
use yew::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::dialog::Dialog;
use crate::components::field::{view_form_buttons, Field, SelectField};
use crate::components::form::{Form, SaveError};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::lists_tabs::ListsTabs;
use crate::components::name_table::{view_delete_entry, view_row_menu, NameTable};
use crate::components::nav_link::NavLink;
use crate::components::page_head::PageHead;
use crate::components::paged_list::use_whole_list;
use crate::components::states::Empty;
use crate::components::tabs::{Choice, Switch};
use crate::components::toast::use_toaster;
use crate::router::Route;

/// What a scraper can fill in.
const FILLS: [(&str, &str); 3] = [
    ("item", "Items"),
    ("collection", "Collections"),
    ("wish", "Wishes"),
];

pub fn view_fills_options(current: &str) -> Html {
    FILLS
        .into_iter()
        .map(|(value, label)| {
            html! { <option {value} selected={value == current}>{ label }</option> }
        })
        .collect()
}

#[function_component(ScrapersPage)]
pub fn scrapers_page() -> Html {
    let scrapers = use_whole_list(|| api::fetch_scrapers(None));
    let shown_type = use_state(String::new);
    let importing = use_state(|| false);
    let confirm = use_state(|| None::<ConfirmRequest>);

    let view_add = |test_id: Option<&'static str>| {
        html! {
            <LinkButton to={Route::ScraperAdd} kind={ButtonKind::Main} icon={Icon::Plus} {test_id}>
                {"Add scraper"}
            </LinkButton>
        }
    };
    let on_import = |open: bool| {
        let importing = importing.clone();
        Callback::from(move |()| importing.set(open))
    };
    let on_imported = {
        let on_close = on_import(false);
        let on_reload = scrapers.on_reload();
        Callback::from(move |()| {
            on_close.emit(());
            on_reload.emit(());
        })
    };

    let view_row = |scraper: &ScraperDto| {
        let edit = Route::ScraperEdit {
            id: scraper.id.clone(),
        };
        let on_delete = {
            let confirm = confirm.clone();
            let on_reload = scrapers.on_reload();
            let scraper = scraper.clone();
            Callback::from(move |_: MouseEvent| {
                let id = scraper.id.clone();
                let on_reload = on_reload.clone();
                confirm.set(Some(ConfirmRequest::delete(
                    "scraper",
                    &scraper.name,
                    "",
                    move || {
                        let id = id.clone();
                        let on_reload = on_reload.clone();
                        async move {
                            api::delete_scraper(&id).await?;
                            on_reload.emit(());
                            Ok(())
                        }
                    },
                )));
            })
        };
        let fills = FILLS.iter().find(|(kind, _)| *kind == scraper.scraper_type);
        html! {
            <tr key={scraper.id.clone()} data-testid={format!("scraper-row-{}", scraper.id)}>
                <td class="nm"><NavLink to={edit.clone()}>{ &scraper.name }</NavLink></td>
                <td data-label="Fills in">{ fills.map_or("", |(_, label)| label) }</td>
                <td data-label="Pages">
                    if let Some(ref pattern) = scraper.url_pattern {
                        <code>{ pattern }</code>
                    }
                </td>
                <td class="hx">{ scraper.content_type.to_uppercase() }</td>
                { view_row_menu(&scraper.name, "scraper-menu", html! {
                    <>
                        <NavLink to={edit}>{ Icon::Edit }{"Edit"}</NavLink>
                        <a
                            href={api::scraper_file_url(&scraper.id)}
                            download=""
                            data-testid="export-scraper-btn"
                        >
                            { Icon::Download }{"Export to file"}
                        </a>
                        <hr />
                        { view_delete_entry(on_delete, "delete-scraper-btn") }
                    </>
                }) }
            </tr>
        }
    };
    let view_table = |all: &[ScraperDto]| {
        let shown: Vec<_> = all
            .iter()
            .filter(|scraper| shown_type.is_empty() || scraper.scraper_type == *shown_type)
            .collect();
        let choices = [("", "All")].into_iter().chain(FILLS);
        let choices: Vec<_> = choices
            .map(|(value, label)| Choice {
                value: value.to_string(),
                label,
                icon: None,
                test_id: None,
            })
            .collect();
        let on_type = shown_type.clone();
        html! {
            <>
                <div class="act">
                    <Switch<String>
                        label="What the scrapers fill in"
                        {choices}
                        value={(*shown_type).clone()}
                        onchange={Callback::from(move |value| on_type.set(value))}
                    />
                </div>
                if shown.is_empty() {
                    <p class="no-match" role="status">{"No scraper fills these in."}</p>
                } else {
                    <NameTable
                        columns={vec![("Fills in", ""), ("Pages", ""), ("Format", "hx")]}
                        test_id="scrapers-table"
                    >
                        { for shown.into_iter().map(view_row) }
                    </NameTable>
                }
            </>
        }
    };

    html! {
        <AppLayout title="Scrapers">
            <ListsTabs current={Route::Scrapers} />
            <div data-testid="scrapers-page">
                <PageHead
                    title="Scrapers"
                    lead="A scraper reads names, images and prices from a web page into a form."
                >
                    { view_add(Some("add-scraper-btn")) }
                    <Button
                        icon={Icon::Upload}
                        onclick={on_import(true).reform(|_: MouseEvent| ())}
                        test_id="import-scraper-btn"
                    >
                        {"Import from file"}
                    </Button>
                </PageHead>
                <section>
                    { scrapers.view(
                        "scrapers",
                        html! {
                            <Empty
                                title="No scrapers yet"
                                text="Make one, or import a file somebody shared."
                                test_id="scrapers-empty"
                            >
                                { view_add(None) }
                            </Empty>
                        },
                        view_table,
                    ) }
                </section>
                <Dialog
                    id="scraper-import"
                    open={*importing}
                    title="Import a scraper"
                    on_close={on_import(false)}
                    test_id="scraper-import-dialog"
                >
                    <ImportForm {on_imported} on_cancel={on_import(false)} />
                </Dialog>
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct ImportFormProps {
    on_imported: Callback<()>,
    on_cancel: Callback<()>,
}

/// Creates a scraper from a file that "Export to file" has made.
#[function_component(ImportForm)]
fn import_form(props: &ImportFormProps) -> Html {
    let toaster = use_toaster();
    let scraper_type = use_state(|| "item".to_string());
    let file = use_state(|| None::<File>);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let on_submit = {
        let scraper_type = scraper_type.clone();
        let file = file.clone();
        let submitting = submitting.clone();
        let error = error.clone();
        let on_imported = props.on_imported.clone();
        Callback::from(move |()| {
            let Some(file) = (*file).clone() else {
                return;
            };
            submitting.set(true);
            error.set(None);
            let scraper_type = scraper_type.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let on_imported = on_imported.clone();
            let toaster = toaster.clone();
            spawn_local(async move {
                match api::import_scraper_file(&scraper_type, &file).await {
                    Ok(created) => {
                        toaster.show(format!("{} imported.", created.name));
                        on_imported.emit(());
                    }
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    html! {
        <>
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="scraper-import-error" />
            }
            <Form onsubmit={on_submit} test_id="scraper-import-form">
                <Field id="scraper-import-file" label="File">
                    <input
                        id="scraper-import-file"
                        type="file"
                        accept=".json,application/json"
                        required=true
                        aria-describedby="scraper-import-file-error"
                        data-testid="scraper-import-file"
                        onchange={Callback::from(move |e: Event| {
                            let input: HtmlInputElement = e.target_unchecked_into();
                            file.set(input.files().and_then(|files| files.get(0)));
                        })}
                    />
                </Field>
                <SelectField
                    id="scraper-import-type"
                    label="Fills in"
                    value={(*scraper_type).clone()}
                    onchange={
                        let scraper_type = scraper_type.clone();
                        Callback::from(move |value| scraper_type.set(value))
                    }
                    test_id="scraper-import-type"
                >
                    { view_fills_options(&scraper_type) }
                </SelectField>
                { view_form_buttons(
                    html! {
                        <Button
                            kind={ButtonKind::Main}
                            submit=true
                            busy={*submitting}
                            test_id="scraper-import-submit"
                        >
                            { if *submitting { "Importing..." } else { "Import" } }
                        </Button>
                    },
                    props.on_cancel.reform(|_: MouseEvent| ()),
                    true,
                ) }
            </Form>
        </>
    }
}
