use koillection_shared::{
    DatumType, ScraperCreateRequest, ScraperDto, ScraperHeaderDto, ScraperPathInput,
    ScraperUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::button::{ButtonKind, LinkButton};
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::form_state::{use_load, use_page_open};
use crate::components::icon::Icon;
use crate::components::layout::AppLayout;
use crate::components::lists_tabs::ListsTabs;
use crate::components::page_head::PageHead;
use crate::components::states::{Empty, Message, MessageKind, Outline, Skeleton};
use crate::components::tabs::{Choice, Switch};
use crate::logic::changes::{changed, non_blank};
use crate::router::Route;

#[function_component(ScrapersPage)]
pub fn scrapers_page() -> Html {
    let scrapers = use_state(Vec::<ScraperDto>::new);
    let filter_type = use_state(|| "all".to_string());
    let loading = use_state(|| true);
    let error = use_state(|| None::<String>);
    let import_type = use_state(|| "item".to_string());
    let import_file = use_state(|| None::<File>);
    let import_status = use_state(|| None::<String>);
    let exported_json = use_state(|| None::<(String, String)>);
    let reload_counter = use_state(|| 0u32);
    let confirm = use_state(|| None::<ConfirmRequest>);

    {
        let scrapers = scrapers.clone();
        let loading = loading.clone();
        let error = error.clone();
        let filter_val = (*filter_type).clone();
        let reload = *reload_counter;

        use_effect_with((filter_val, reload), move |(ftype, _)| {
            let ftype = ftype.clone();
            loading.set(true);
            spawn_local(async move {
                let query = if ftype == "all" {
                    None
                } else {
                    Some(ftype.as_str())
                };
                match api::fetch_scrapers(query).await {
                    Ok(list) => {
                        scrapers.set(list);
                        error.set(None);
                    }
                    Err(err) => error.set(Some(err)),
                }
                loading.set(false);
            });
            || ()
        });
    }

    let on_delete = {
        let reload_counter = reload_counter.clone();
        let confirm = confirm.clone();
        Callback::from(move |(id, name): (String, String)| {
            let reload_counter = reload_counter.clone();
            confirm.set(Some(ConfirmRequest::delete(
                "scraper",
                &name,
                "",
                move || {
                    let id = id.clone();
                    let reload_counter = reload_counter.clone();
                    async move {
                        api::delete_scraper(&id).await?;
                        reload_counter.set(*reload_counter + 1);
                        Ok(())
                    }
                },
            )));
        })
    };

    let on_export = {
        let error = error.clone();
        let exported_json = exported_json.clone();
        Callback::from(move |(id, name): (String, String)| {
            let error = error.clone();
            let exported_json = exported_json.clone();
            spawn_local(async move {
                match api::export_scraper_json(&id).await {
                    Ok(json) => exported_json.set(Some((name, json))),
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    let on_import_submit = {
        let import_type = import_type.clone();
        let import_file = import_file.clone();
        let import_status = import_status.clone();
        let error = error.clone();
        let reload_counter = reload_counter.clone();
        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            let Some(file) = (*import_file).clone() else {
                error.set(Some(
                    "Please select a JSON scraper file to import.".to_string(),
                ));
                return;
            };
            let stype = (*import_type).clone();
            let import_status = import_status.clone();
            let error = error.clone();
            let reload_counter = reload_counter.clone();
            spawn_local(async move {
                match api::import_scraper_file(&stype, &file).await {
                    Ok(created) => {
                        import_status.set(Some(format!("Imported scraper '{}'.", created.name)));
                        error.set(None);
                        reload_counter.set(*reload_counter + 1);
                    }
                    Err(err) => error.set(Some(err)),
                }
            });
        })
    };

    html! {
        <AppLayout title="Scrapers">
            <ListsTabs current={Route::Scrapers} />
            <div class="page-content" data-testid="scrapers-page">
                <PageHead
                    title="Scrapers"
                    lead="A scraper reads the fields of a web page or a file."
                >
                    <LinkButton
                        to={Route::ScraperAdd}
                        kind={ButtonKind::Main}
                        icon={Icon::Plus}
                        test_id="add-scraper-btn"
                    >
                        {"Add scraper"}
                    </LinkButton>
                </PageHead>

                <div class="filter-bar">
                    <Switch<String>
                        label="Type of scraper"
                        choices={[("all", "All"), ("item", "Items"), ("collection", "Collections"), ("wish", "Wishes")]
                            .map(|(value, label)| Choice {
                                value: value.to_string(),
                                label,
                                icon: None,
                                test_id: None,
                            })
                            .to_vec()}
                        value={(*filter_type).clone()}
                        onchange={Callback::from(move |value| filter_type.set(value))}
                    />
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }
                if let Some(ref msg) = *import_status {
                    <Message kind={MessageKind::Ok}>{ msg }</Message>
                }

                if *loading {
                    <Skeleton outline={Outline::Table} label="Loading scrapers..." />
                } else if scrapers.is_empty() {
                    <Empty title="No scrapers configured yet." />
                } else {
                    <table class="data-table" data-testid="scrapers-table">
                        <thead>
                            <tr>
                                <th>{"Name"}</th>
                                <th>{"Type"}</th>
                                <th>{"Format"}</th>
                                <th>{"URL Pattern"}</th>
                                <th>{"Paths"}</th>
                                <th>{"Actions"}</th>
                            </tr>
                        </thead>
                        <tbody>
                            { for scrapers.iter().map(|s| {
                                let sid = s.id.clone();
                                let sname = s.name.clone();
                                let to_delete = (s.id.clone(), s.name.clone());
                                let on_del = on_delete.clone();
                                let on_exp = on_export.clone();
                                html! {
                                    <tr key={s.id.clone()}>
                                        <td>{ &s.name }</td>
                                        <td><span class="badge">{ &s.scraper_type }</span></td>
                                        <td><span class="badge">{ &s.content_type }</span></td>
                                        <td>{ s.url_pattern.as_deref().unwrap_or("—") }</td>
                                        <td>{ s.data_paths.len() }</td>
                                        <td class="actions-cell">
                                            <Link<Route>
                                                to={Route::ScraperEdit { id: s.id.clone() }}
                                                classes="btn btn-secondary btn-sm"
                                            >
                                                {"Edit"}
                                            </Link<Route>>
                                            <button
                                                type="button"
                                                class="btn btn-secondary btn-sm"
                                                onclick={Callback::from(move |_| on_exp.emit((sid.clone(), sname.clone())))}
                                            >
                                                {"Export JSON"}
                                            </button>
                                            <button
                                                type="button"
                                                class="btn btn-danger btn-sm"
                                                data-testid="delete-scraper-btn"
                                                onclick={Callback::from(move |_| on_del.emit(to_delete.clone()))}
                                            >
                                                {"Delete"}
                                            </button>
                                        </td>
                                    </tr>
                                }
                            }) }
                        </tbody>
                    </table>
                }

                if let Some((ref exp_name, ref exp_json)) = *exported_json {
                    <div class="card" data-testid="scraper-export-preview">
                        <h2>{ format!("Exported JSON: {exp_name}") }</h2>
                        <pre class="code-block">{ exp_json }</pre>
                    </div>
                }

                <div class="card" style="margin-top: 1.5rem;">
                    <h2>{"Import Scraper from JSON"}</h2>
                    <form data-testid="scraper-import-form" onsubmit={on_import_submit}>
                        <div class="form-group">
                            <label>{"Target Type"}</label>
                            <select
                                data-testid="scraper-import-type"
                                value={(*import_type).clone()}
                                onchange={{
                                    let import_type = import_type.clone();
                                    Callback::from(move |e: Event| {
                                        import_type.set(e.target_unchecked_into::<HtmlSelectElement>().value());
                                    })
                                }}
                            >
                                <option value="item">{"Item"}</option>
                                <option value="collection">{"Collection"}</option>
                                <option value="wish">{"Wish"}</option>
                            </select>
                        </div>
                        <div class="form-group">
                            <label>{"Scraper JSON File"}</label>
                            <input
                                type="file"
                                accept=".json,application/json"
                                data-testid="scraper-import-file"
                                onchange={{
                                    let import_file = import_file.clone();
                                    Callback::from(move |e: Event| {
                                        let input: HtmlInputElement = e.target_unchecked_into();
                                        import_file.set(input.files().and_then(|l| l.get(0)));
                                    })
                                }}
                            />
                        </div>
                        <button type="submit" class="btn btn-primary btn-sm" data-testid="scraper-import-submit">
                            {"Import"}
                        </button>
                    </form>
                </div>
                <ConfirmDialog request={confirm} />
            </div>
        </AppLayout>
    }
}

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
        "Edit Scraper"
    } else {
        "Add Scraper"
    };

    html! {
        <AppLayout {title}>
            { loader.view(|scraper| html! { <ScraperForm scraper={(*scraper).clone()} /> }) }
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
    let page_open = use_page_open();
    let saved = props.scraper.as_ref();
    let is_edit = saved.is_some();
    let initial =
        |get: fn(&ScraperDto) -> &str, default: &str| saved.map_or(default, get).to_string();

    let name = use_state(|| initial(|s| &s.name, ""));
    let scraper_type = use_state(|| initial(|s| &s.scraper_type, "item"));
    let content_type = use_state(|| initial(|s| &s.content_type, "html"));
    let url_pattern = use_state(|| initial(|s| s.url_pattern.as_deref().unwrap_or_default(), ""));
    let name_path = use_state(|| initial(|s| s.name_path.as_deref().unwrap_or_default(), ""));
    let image_path = use_state(|| initial(|s| s.image_path.as_deref().unwrap_or_default(), ""));
    let price_path = use_state(|| initial(|s| s.price_path.as_deref().unwrap_or_default(), ""));
    let headers = use_state(|| saved.map(|s| s.headers.clone()).unwrap_or_default());
    let data_paths = use_state(|| saved.map(path_inputs).unwrap_or_default());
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

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let paths: Vec<ScraperPathInput> = (*data_paths)
                .iter()
                .enumerate()
                .map(|(i, p)| ScraperPathInput {
                    position: Some(i as i32),
                    ..p.clone()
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
                        headers: changed(&old.headers, &*headers),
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
                        headers: (*headers).clone(),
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

    html! {
            <div class="page-content">
                <div class="page-header">
                    <h1>{ if is_edit { "Edit Scraper" } else { "Add Scraper" } }</h1>
                    <Link<Route> to={Route::Scrapers} classes="btn btn-secondary">
                        {"Back to Scrapers"}
                    </Link<Route>>
                </div>

                if let Some(ref err) = *error {
                    <Message kind={MessageKind::Error}>{ err }</Message>
                }

                <form class="entity-form" data-testid="scraper-form" onsubmit={on_submit}>
                    <div class="form-group">
                        <label>{"Name"}</label>
                        <input
                            type="text"
                            required=true
                            data-testid="scraper-name-input"
                            value={(*name).clone()}
                            oninput={{
                                let name = name.clone();
                                Callback::from(move |e: InputEvent| {
                                    name.set(e.target_unchecked_into::<HtmlInputElement>().value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-group">
                        <label>{"Entity Type"}</label>
                        <select
                            data-testid="scraper-type-select"
                            value={(*scraper_type).clone()}
                            onchange={{
                                let scraper_type = scraper_type.clone();
                                Callback::from(move |e: Event| {
                                    scraper_type.set(e.target_unchecked_into::<HtmlSelectElement>().value());
                                })
                            }}
                        >
                            <option value="item" selected={*scraper_type == "item"}>{"Item"}</option>
                            <option value="collection" selected={*scraper_type == "collection"}>{"Collection"}</option>
                            <option value="wish" selected={*scraper_type == "wish"}>{"Wish"}</option>
                        </select>
                    </div>

                    <div class="form-group">
                        <label>{"Content Type"}</label>
                        <select
                            data-testid="scraper-content-type-select"
                            value={(*content_type).clone()}
                            onchange={{
                                let content_type = content_type.clone();
                                Callback::from(move |e: Event| {
                                    content_type.set(e.target_unchecked_into::<HtmlSelectElement>().value());
                                })
                            }}
                        >
                            <option value="html" selected={*content_type == "html"}>{"HTML (XPath)"}</option>
                            <option value="json" selected={*content_type == "json"}>{"JSON (JMESPath)"}</option>
                        </select>
                    </div>

                    <div class="form-group">
                        <label>{"URL Pattern (optional, for auto-selecting this scraper)"}</label>
                        <input
                            type="text"
                            data-testid="scraper-url-pattern-input"
                            placeholder="https://example.com/books/*"
                            value={(*url_pattern).clone()}
                            oninput={{
                                let url_pattern = url_pattern.clone();
                                Callback::from(move |e: InputEvent| {
                                    url_pattern.set(e.target_unchecked_into::<HtmlInputElement>().value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-group">
                        <label>{"Name Path (wrap expressions in #...#)"}</label>
                        <input
                            type="text"
                            data-testid="scraper-name-path-input"
                            placeholder={if *content_type == "json" { "#book.title#" } else { "#//h1#" }}
                            value={(*name_path).clone()}
                            oninput={{
                                let name_path = name_path.clone();
                                Callback::from(move |e: InputEvent| {
                                    name_path.set(e.target_unchecked_into::<HtmlInputElement>().value());
                                })
                            }}
                        />
                    </div>

                    <div class="form-group">
                        <label>{"Image Path"}</label>
                        <input
                            type="text"
                            data-testid="scraper-image-path-input"
                            placeholder={if *content_type == "json" { "#book.cover#" } else { "#//img[@class='cover']/@src#" }}
                            value={(*image_path).clone()}
                            oninput={{
                                let image_path = image_path.clone();
                                Callback::from(move |e: InputEvent| {
                                    image_path.set(e.target_unchecked_into::<HtmlInputElement>().value());
                                })
                            }}
                        />
                    </div>

                    if *scraper_type == "wish" {
                        <div class="form-group">
                            <label>{"Price Path"}</label>
                            <input
                                type="text"
                                data-testid="scraper-price-path-input"
                                placeholder={if *content_type == "json" { "#price#" } else { "#//span[@class='price']#" }}
                                value={(*price_path).clone()}
                                oninput={{
                                    let price_path = price_path.clone();
                                    Callback::from(move |e: InputEvent| {
                                        price_path.set(e.target_unchecked_into::<HtmlInputElement>().value());
                                    })
                                }}
                            />
                        </div>
                    }

                    <div class="form-section">
                        <div class="section-header">
                            <h2>{"Custom HTTP Headers"}</h2>
                            <button
                                type="button"
                                class="btn btn-secondary btn-sm"
                                data-testid="add-header-btn"
                                onclick={{
                                    let headers = headers.clone();
                                    Callback::from(move |_| {
                                        let mut next = (*headers).clone();
                                        next.push(ScraperHeaderDto::default());
                                        headers.set(next);
                                    })
                                }}
                            >
                                {"Add Header"}
                            </button>
                        </div>
                        { for headers.iter().enumerate().map(|(idx, hdr)| {
                            let headers_k = headers.clone();
                            let headers_v = headers.clone();
                            let headers_rm = headers.clone();
                            html! {
                                <div class="dynamic-row" key={idx}>
                                    <input
                                        type="text"
                                        placeholder="Header Name"
                                        value={hdr.header.clone()}
                                        oninput={Callback::from(move |e: InputEvent| {
                                            let mut next = (*headers_k).clone();
                                            if let Some(item) = next.get_mut(idx) {
                                                item.header = e.target_unchecked_into::<HtmlInputElement>().value();
                                            }
                                            headers_k.set(next);
                                        })}
                                    />
                                    <input
                                        type="text"
                                        placeholder="Header Value"
                                        value={hdr.value.clone()}
                                        oninput={Callback::from(move |e: InputEvent| {
                                            let mut next = (*headers_v).clone();
                                            if let Some(item) = next.get_mut(idx) {
                                                item.value = e.target_unchecked_into::<HtmlInputElement>().value();
                                            }
                                            headers_v.set(next);
                                        })}
                                    />
                                    <button
                                        type="button"
                                        class="btn btn-danger btn-sm"
                                        onclick={Callback::from(move |_| {
                                            let mut next = (*headers_rm).clone();
                                            if idx < next.len() {
                                                next.remove(idx);
                                            }
                                            headers_rm.set(next);
                                        })}
                                    >
                                        {"Remove"}
                                    </button>
                                </div>
                            }
                        }) }
                    </div>

                    <div class="form-section">
                        <div class="section-header">
                            <h2>{"Data Paths"}</h2>
                            <button
                                type="button"
                                class="btn btn-secondary btn-sm"
                                data-testid="add-path-btn"
                                onclick={{
                                    let data_paths = data_paths.clone();
                                    Callback::from(move |_| {
                                        let mut next = (*data_paths).clone();
                                        next.push(ScraperPathInput {
                                            name: String::new(),
                                            path_type: "text".to_string(),
                                            path: String::new(),
                                            position: Some(next.len() as i32),
                                        });
                                        data_paths.set(next);
                                    })
                                }}
                            >
                                {"Add Path"}
                            </button>
                        </div>
                        { for data_paths.iter().enumerate().map(|(idx, p)| {
                            let dp_name = data_paths.clone();
                            let dp_type = data_paths.clone();
                            let dp_path = data_paths.clone();
                            let dp_rm = data_paths.clone();
                            html! {
                                <div class="dynamic-row" key={idx}>
                                    <input
                                        type="text"
                                        placeholder="Field Label"
                                        data-testid={format!("path-name-{idx}")}
                                        value={p.name.clone()}
                                        oninput={Callback::from(move |e: InputEvent| {
                                            let mut next = (*dp_name).clone();
                                            if let Some(item) = next.get_mut(idx) {
                                                item.name = e.target_unchecked_into::<HtmlInputElement>().value();
                                            }
                                            dp_name.set(next);
                                        })}
                                    />
                                    <select
                                        data-testid={format!("path-type-{idx}")}
                                        value={p.path_type.clone()}
                                        onchange={Callback::from(move |e: Event| {
                                            let mut next = (*dp_type).clone();
                                            if let Some(item) = next.get_mut(idx) {
                                                item.path_type = e.target_unchecked_into::<HtmlSelectElement>().value();
                                            }
                                            dp_type.set(next);
                                        })}
                                    >
                                        { for allowed_types.iter().map(|t| {
                                            html! {
                                                <option value={*t} selected={p.path_type == *t}>{ *t }</option>
                                            }
                                        }) }
                                    </select>
                                    <input
                                        type="text"
                                        placeholder="#//div[@class='author']#"
                                        data-testid={format!("path-expr-{idx}")}
                                        value={p.path.clone()}
                                        oninput={Callback::from(move |e: InputEvent| {
                                            let mut next = (*dp_path).clone();
                                            if let Some(item) = next.get_mut(idx) {
                                                item.path = e.target_unchecked_into::<HtmlInputElement>().value();
                                            }
                                            dp_path.set(next);
                                        })}
                                    />
                                    <button
                                        type="button"
                                        class="btn btn-danger btn-sm"
                                        onclick={Callback::from(move |_| {
                                            let mut next = (*dp_rm).clone();
                                            if idx < next.len() {
                                                next.remove(idx);
                                            }
                                            dp_rm.set(next);
                                        })}
                                    >
                                        {"Remove"}
                                    </button>
                                </div>
                            }
                        }) }
                    </div>

                    <div class="form-actions">
                        <button
                            type="submit"
                            class="btn btn-primary"
                            data-testid="scraper-submit"
                            disabled={*submitting}
                        >
                            { if *submitting { "Saving..." } else { "Save Scraper" } }
                        </button>
                    </div>
                </form>
            </div>
    }
}
