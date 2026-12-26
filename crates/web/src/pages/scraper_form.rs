use koillection_shared::{
    DatumType, ScraperCreateRequest, ScraperDto, ScraperHeaderDto, ScraperPathInput,
    ScraperUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{Button, ButtonKind};
use crate::components::field::{view_form_buttons, SelectField, TextField};
use crate::components::form::{Form, SaveError};
use crate::components::form_rows::{use_fill_added, view_remove, RowInput, RowSelect};
use crate::components::form_state::{unlisted_option, use_edited, use_load, use_page_open, Edited};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::page_head::{PageHead, SectionHead};
use crate::logic::changes::{changed, non_blank};
use crate::logic::rows::Rows;
use crate::pages::scrapers::view_fills_options;
use crate::router::Route;

#[derive(Properties, PartialEq)]
pub struct ScraperFormProps {
    #[prop_or_default]
    pub id: Option<String>,
}

/// Data paths as the form edits them. Their position is their place in the list.
fn path_inputs(scraper: &ScraperDto) -> Vec<ScraperPathInput> {
    let paths = scraper.data_paths.iter().enumerate();
    paths
        .map(|(i, p)| ScraperPathInput {
            name: p.name.clone(),
            path_type: p.path_type.clone(),
            path: p.path.clone(),
            position: Some(i as i32),
        })
        .collect()
}

#[function_component(ScraperFormPage)]
pub fn scraper_form_page(props: &ScraperFormProps) -> Html {
    let loader = {
        let id = props.id.clone();
        use_load(move || {
            let id = id.clone();
            async move {
                Ok(match id {
                    Some(id) => Some(api::fetch_scraper(&id).await?),
                    None => None,
                })
            }
        })
    };
    let title = if props.id.is_some() {
        "Edit scraper"
    } else {
        "Add scraper"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|scraper| html! {
                <>
                    <PageHead {title} />
                    <ScraperForm scraper={(*scraper).clone()} />
                </>
            }) }
        </AppLayout>
    }
}

#[derive(Properties, PartialEq)]
struct ScraperFormInnerProps {
    /// `None` for a new scraper.
    scraper: Option<ScraperDto>,
}

#[function_component(ScraperForm)]
fn scraper_form(props: &ScraperFormInnerProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let cancel_navigator = navigator.clone();
    let page_open = use_page_open();
    let saved = props.scraper.as_ref();
    let initial =
        |get: fn(&ScraperDto) -> &str, default: &str| saved.map_or(default, get).to_string();

    let name = use_state(|| initial(|s| &s.name, ""));
    let scraper_type = use_state(|| initial(|s| &s.scraper_type, "item"));
    let content_type = use_state(|| initial(|s| &s.content_type, "html"));
    let url_pattern = use_state(|| initial(|s| s.url_pattern.as_deref().unwrap_or_default(), ""));
    let name_path = use_state(|| initial(|s| s.name_path.as_deref().unwrap_or_default(), ""));
    let image_path = use_state(|| initial(|s| s.image_path.as_deref().unwrap_or_default(), ""));
    let price_path = use_state(|| initial(|s| s.price_path.as_deref().unwrap_or_default(), ""));
    let headers = use_edited(|| Rows::new(saved.map(|s| s.headers.clone()).unwrap_or_default()));
    let data_paths = use_edited(|| Rows::new(saved.map(path_inputs).unwrap_or_default()));
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    let allowed_types: &[&str] = if *scraper_type == "item" {
        &DatumType::AVAILABLE_FOR_ITEM_SCRAPING
    } else {
        &DatumType::AVAILABLE_FOR_SCRAPING
    };

    let on_submit = {
        let saved = props.scraper.clone();
        let name = name.clone();
        let scraper_type = scraper_type.clone();
        let content_type = content_type.clone();
        let url_pattern = url_pattern.clone();
        let name_path = name_path.clone();
        let image_path = image_path.clone();
        let price_path = price_path.clone();
        let headers = headers.clone();
        let data_paths = data_paths.clone();
        let submitting = submitting.clone();
        let error = error.clone();

        Callback::from(move |()| {
            submitting.set(true);
            error.set(None);

            let paths: Vec<ScraperPathInput> = data_paths
                .values()
                .into_iter()
                .zip(0..)
                .map(|(path, position)| ScraperPathInput {
                    position: Some(position),
                    ..path
                })
                .collect();
            let saved = saved.clone();
            let name = name.clone();
            let scraper_type = scraper_type.clone();
            let content_type = content_type.clone();
            let url_pattern = url_pattern.clone();
            let name_path = name_path.clone();
            let image_path = image_path.clone();
            let price_path = price_path.clone();
            let headers = headers.clone();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();
            let page_open = page_open.clone();

            spawn_local(async move {
                let res = if let Some(old) = saved {
                    // An empty text clears the value
                    let changed_path = |saved: &Option<String>, now: &str| {
                        changed(saved.as_deref().unwrap_or_default(), now)
                    };
                    let req = ScraperUpdateRequest {
                        name: changed(&old.name, &*name),
                        scraper_type: changed(&old.scraper_type, &*scraper_type),
                        content_type: changed(&old.content_type, &*content_type),
                        url_pattern: changed_path(&old.url_pattern, &url_pattern),
                        name_path: changed_path(&old.name_path, &name_path),
                        image_path: changed_path(&old.image_path, &image_path),
                        price_path: changed_path(&old.price_path, &price_path),
                        headers: changed(&old.headers, &headers.values()),
                        data_paths: changed(&path_inputs(&old), &paths),
                    };
                    api::update_scraper(&old.id, &req).await
                } else {
                    let req = ScraperCreateRequest {
                        name: (*name).clone(),
                        scraper_type: (*scraper_type).clone(),
                        content_type: (*content_type).clone(),
                        url_pattern: non_blank(&url_pattern),
                        name_path: non_blank(&name_path),
                        image_path: non_blank(&image_path),
                        price_path: non_blank(&price_path),
                        headers: headers.values(),
                        data_paths: paths,
                    };
                    api::create_scraper(&req).await
                };

                match res {
                    Ok(_) if page_open.get() => navigator.push(&Route::Scrapers),
                    Ok(_) => {}
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    let on_cancel = Callback::from(move |_: MouseEvent| cancel_navigator.push(&Route::Scrapers));
    let on_set = |state: &UseStateHandle<String>| {
        let state = state.clone();
        Callback::from(move |text| state.set(text))
    };
    let fill_path = use_fill_added(data_paths.last_key(), path_id);
    let on_add_path = {
        let data_paths = data_paths.clone();
        Callback::from(move |_: MouseEvent| {
            fill_path.emit(());
            data_paths.edit(|rows| {
                rows.add(ScraperPathInput {
                    path_type: "text".to_string(),
                    ..Default::default()
                });
            });
        })
    };
    let fill_header = use_fill_added(headers.last_key(), header_id);
    let on_add_header = {
        let headers = headers.clone();
        Callback::from(move |_: MouseEvent| {
            fill_header.emit(());
            headers.edit(|rows| rows.add(ScraperHeaderDto::default()));
        })
    };
    // Examples in the language of the pages
    let example = |html: &'static str, json: &'static str| {
        if *content_type == "json" {
            json
        } else {
            html
        }
    };

    html! {
        <>
            if let Some(ref err) = *error {
                <SaveError text={err.clone()} test_id="scraper-form-error" />
            }
            <Form onsubmit={on_submit} test_id="scraper-form">
                <TextField
                    id="scraper-name"
                    label="Name"
                    required=true
                    value={(*name).clone()}
                    oninput={on_set(&name)}
                    test_id="scraper-name-input"
                />
                <div class="g2">
                    <SelectField
                        id="scraper-type"
                        label="Fills in"
                        value={(*scraper_type).clone()}
                        onchange={on_set(&scraper_type)}
                        test_id="scraper-type-select"
                    >
                        { view_fills_options(&scraper_type) }
                    </SelectField>
                    <SelectField
                        id="scraper-content-type"
                        label="Pages are"
                        value={(*content_type).clone()}
                        onchange={on_set(&content_type)}
                        test_id="scraper-content-type-select"
                    >
                        <option value="html" selected={*content_type == "html"}>
                            {"HTML, read with XPath"}
                        </option>
                        <option value="json" selected={*content_type == "json"}>
                            {"JSON, read with JMESPath"}
                        </option>
                    </SelectField>
                </div>
                <TextField
                    id="scraper-url-pattern"
                    label="Address pattern"
                    optional=true
                    help="The scraper is chosen for you when a web address fits this pattern."
                    placeholder="https://example.com/books/*"
                    value={(*url_pattern).clone()}
                    oninput={on_set(&url_pattern)}
                    test_id="scraper-url-pattern-input"
                />
                <section>
                    <SectionHead title="Where to find the values" />
                    <p class="mute intro">{"Write each path between two # signs. Text around them is kept."}</p>
                    <TextField
                        id="scraper-name-path"
                        label="Name"
                        optional=true
                        placeholder={example("#//h1#", "#book.title#")}
                        value={(*name_path).clone()}
                        oninput={on_set(&name_path)}
                        test_id="scraper-name-path-input"
                    />
                    <TextField
                        id="scraper-image-path"
                        label="Image"
                        optional=true
                        placeholder={example("#//img[@class='cover']/@src#", "#book.cover#")}
                        value={(*image_path).clone()}
                        oninput={on_set(&image_path)}
                        test_id="scraper-image-path-input"
                    />
                    if *scraper_type == "wish" {
                        <TextField
                            id="scraper-price-path"
                            label="Price"
                            optional=true
                            placeholder={example("#//span[@class='price']#", "#price#")}
                            value={(*price_path).clone()}
                            oninput={on_set(&price_path)}
                            test_id="scraper-price-path-input"
                        />
                    }
                    <div>
                        { for data_paths.iter().enumerate().map(|(idx, (key, path))| {
                            let placeholder = example("#//div[@class='author']#", "#book.author#");
                            view_path(idx, key, path, allowed_types, placeholder, &data_paths)
                        }) }
                    </div>
                    <div class="act add-fields">
                        <Button icon={Icon::Plus} onclick={on_add_path} test_id="add-path-btn">
                            {"Add field"}
                        </Button>
                    </div>
                </section>
                <section>
                    <SectionHead title="Request headers" />
                    <p class="mute intro">{"Only if the site needs them."}</p>
                    <div>
                        { for headers.iter().enumerate().map(|(idx, (key, header))| {
                            view_header(idx, key, header, &headers)
                        }) }
                    </div>
                    <div class="act add-fields">
                        <Button icon={Icon::Plus} onclick={on_add_header} test_id="add-header-btn">
                            {"Add header"}
                        </Button>
                    </div>
                </section>
                { view_form_buttons(
                    html! {
                        <Button
                            kind={ButtonKind::Main}
                            submit=true
                            busy={*submitting}
                            test_id="scraper-submit"
                        >
                            { if *submitting { "Saving..." } else { "Save scraper" } }
                        </Button>
                    },
                    on_cancel,
                    false,
                ) }
            </Form>
        </>
    }
}

/// A callback that sets a text of the row `key`.
fn on_text<T: Clone + 'static>(
    rows: &Edited<Rows<T>>,
    key: u32,
    set: fn(&mut T, String),
) -> Callback<String> {
    let rows = rows.clone();
    Callback::from(move |text: String| {
        rows.edit(move |rows| rows.edit(key, |value| set(value, text)));
    })
}

fn on_remove<T: Clone + 'static>(rows: &Edited<Rows<T>>, key: u32) -> Callback<()> {
    let rows = rows.clone();
    Callback::from(move |()| rows.edit(move |rows| rows.remove(key)))
}

/// What a row is called for screen readers.
fn row_name<'a>(name: &'a str, fallback: &'a str) -> &'a str {
    match name.trim() {
        "" => fallback,
        name => name,
    }
}

fn path_id(key: u32) -> String {
    format!("scraper-path-{key}")
}

fn view_path(
    idx: usize,
    key: u32,
    path: &ScraperPathInput,
    allowed_types: &[&str],
    placeholder: &'static str,
    paths: &Edited<Rows<ScraperPathInput>>,
) -> Html {
    let fallback = format!("field {}", idx + 1);
    let name = row_name(&path.name, &fallback);
    let type_label = |value: &str| {
        DatumType::ALL
            .iter()
            .find(|t| t.as_str() == value)
            .map_or_else(|| value.to_string(), |t| t.display_label().to_string())
    };
    html! {
        <div class="fr path" {key} role="group" aria-label={format!("Field {}", idx + 1)}>
            <div class="lb">
                <RowInput
                    id={path_id(key)}
                    label="Label"
                    placeholder="Label"
                    value={path.name.clone()}
                    oninput={on_text(paths, key, |path, name| path.name = name)}
                    test_id={format!("path-name-{idx}")}
                />
            </div>
            <div class="vl">
                <RowInput
                    id={format!("scraper-path-{key}-path")}
                    label={format!("Path of {name}")}
                    {placeholder}
                    value={path.path.clone()}
                    oninput={on_text(paths, key, |path, text| path.path = text)}
                    test_id={format!("path-expr-{idx}")}
                />
            </div>
            <RowSelect
                id={format!("scraper-path-{key}-type")}
                label={format!("Type of {name}")}
                value={path.path_type.clone()}
                onchange={on_text(paths, key, |path, path_type| path.path_type = path_type)}
                test_id={format!("path-type-{idx}")}
            >
                // Wishes and collections have fewer types than items
                { unlisted_option(
                    path.path_type.as_str(),
                    allowed_types.iter().copied(),
                    &type_label(&path.path_type),
                ) }
                { for allowed_types.iter().map(|t| html! {
                    <option value={t.to_string()} selected={path.path_type == *t}>
                        { type_label(t) }
                    </option>
                }) }
            </RowSelect>
            { view_remove(name, on_remove(paths, key), format!("path-remove-{idx}")) }
        </div>
    }
}

fn header_id(key: u32) -> String {
    format!("scraper-header-{key}")
}

fn view_header(
    idx: usize,
    key: u32,
    header: &ScraperHeaderDto,
    headers: &Edited<Rows<ScraperHeaderDto>>,
) -> Html {
    let fallback = format!("header {}", idx + 1);
    let name = row_name(&header.header, &fallback);
    html! {
        <div class="fr two" {key} role="group" aria-label={format!("Header {}", idx + 1)}>
            <div class="lb">
                <RowInput
                    id={header_id(key)}
                    label="Name of the header"
                    placeholder="Name"
                    value={header.header.clone()}
                    oninput={on_text(headers, key, |header, name| header.header = name)}
                    test_id={format!("header-name-{idx}")}
                />
            </div>
            <div class="vl">
                <RowInput
                    id={format!("scraper-header-{key}-value")}
                    label={format!("Value of {name}")}
                    placeholder="Value"
                    value={header.value.clone()}
                    oninput={on_text(headers, key, |header, value| header.value = value)}
                    test_id={format!("header-value-{idx}")}
                />
            </div>
            { view_remove(name, on_remove(headers, key), format!("header-remove-{idx}")) }
        </div>
    }
}
