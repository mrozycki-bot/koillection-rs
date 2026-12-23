use koillection_shared::{
    DatumType, ScraperCreateRequest, ScraperDto, ScraperHeaderDto, ScraperPathInput,
    ScraperUpdateRequest,
};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;
use yew_router::prelude::*;

use crate::api;
use crate::components::confirm_dialog::{ConfirmDialog, ConfirmRequest};
use crate::components::layout::AppLayout;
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
            <div class="page-content" data-testid="scrapers-page">
                <div class="page-header">
                    <h1>{"Scrapers"}</h1>
                    <Link<Route> to={Route::ScraperAdd} classes="btn btn-primary">
                        <span data-testid="add-scraper-btn">{"Add Scraper"}</span>
                    </Link<Route>>
                </div>

                <div class="filter-bar">
                    { for [("all", "All"), ("item", "Items"), ("collection", "Collections"), ("wish", "Wishes")].iter().map(|(val, label)| {
                        let val_str = (*val).to_string();
                        let active = *filter_type == val_str;
                        let filter_type = filter_type.clone();
                        html! {
                            <button
                                type="button"
                                class={if active { "btn btn-primary btn-sm" } else { "btn btn-secondary btn-sm" }}
                                onclick={Callback::from(move |_| filter_type.set(val_str.clone()))}
                            >
                                { *label }
                            </button>
                        }
                    }) }
                </div>

                if let Some(ref err) = *error {
                    <div class="alert alert-error">{ err }</div>
                }
                if let Some(ref msg) = *import_status {
                    <div class="alert alert-success">{ msg }</div>
                }

                if *loading {
                    <p>{"Loading scrapers..."}</p>
                } else if scrapers.is_empty() {
                    <p class="empty-state">{"No scrapers configured yet."}</p>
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
                        <h3>{ format!("Exported JSON: {exp_name}") }</h3>
                        <pre class="code-block">{ exp_json }</pre>
                    </div>
                }

                <div class="card" style="margin-top: 1.5rem;">
                    <h3>{"Import Scraper from JSON"}</h3>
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

#[function_component(ScraperFormPage)]
pub fn scraper_form_page(props: &ScraperFormProps) -> Html {
    let navigator = use_navigator().expect("Navigator must be available");
    let is_edit = props.id.is_some();

    let name = use_state(String::new);
    let scraper_type = use_state(|| "item".to_string());
    let content_type = use_state(|| "html".to_string());
    let url_pattern = use_state(String::new);
    let name_path = use_state(String::new);
    let image_path = use_state(String::new);
    let price_path = use_state(String::new);
    let headers = use_state(Vec::<ScraperHeaderDto>::new);
    let data_paths = use_state(Vec::<ScraperPathInput>::new);
    let submitting = use_state(|| false);
    let error = use_state(|| None::<String>);

    {
        let edit_id = props.id.clone();
        let name = name.clone();
        let scraper_type = scraper_type.clone();
        let content_type = content_type.clone();
        let url_pattern = url_pattern.clone();
        let name_path = name_path.clone();
        let image_path = image_path.clone();
        let price_path = price_path.clone();
        let headers = headers.clone();
        let data_paths = data_paths.clone();
        let error = error.clone();

        use_effect_with(edit_id, move |id_opt| {
            if let Some(ref sid) = *id_opt {
                let sid = sid.clone();
                spawn_local(async move {
                    match api::fetch_scraper(&sid).await {
                        Ok(s) => {
                            name.set(s.name);
                            scraper_type.set(s.scraper_type);
                            content_type.set(s.content_type);
                            url_pattern.set(s.url_pattern.unwrap_or_default());
                            name_path.set(s.name_path.unwrap_or_default());
                            image_path.set(s.image_path.unwrap_or_default());
                            price_path.set(s.price_path.unwrap_or_default());
                            headers.set(s.headers);
                            data_paths.set(
                                s.data_paths
                                    .into_iter()
                                    .map(|p| ScraperPathInput {
                                        name: p.name,
                                        path_type: p.path_type,
                                        path: p.path,
                                        position: Some(p.position),
                                    })
                                    .collect(),
                            );
                        }
                        Err(err) => error.set(Some(err)),
                    }
                });
            }
            || ()
        });
    }

    let allowed_types: &[&str] = if *scraper_type == "item" {
        &DatumType::AVAILABLE_FOR_ITEM_SCRAPING
    } else {
        &DatumType::AVAILABLE_FOR_SCRAPING
    };

    let on_submit = {
        let edit_id = props.id.clone();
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
        let navigator = navigator.clone();

        Callback::from(move |e: SubmitEvent| {
            e.prevent_default();
            submitting.set(true);
            error.set(None);

            let edit_id = edit_id.clone();
            let name_val = (*name).clone();
            let stype_val = (*scraper_type).clone();
            let ctype_val = (*content_type).clone();
            let pat_val = (*url_pattern).clone();
            let npath_val = (*name_path).clone();
            let ipath_val = (*image_path).clone();
            let ppath_val = (*price_path).clone();
            let hdrs_val = (*headers).clone();
            let paths_val: Vec<ScraperPathInput> = (*data_paths)
                .iter()
                .enumerate()
                .map(|(i, p)| ScraperPathInput {
                    name: p.name.clone(),
                    path_type: p.path_type.clone(),
                    path: p.path.clone(),
                    position: Some(i as i32),
                })
                .collect();
            let submitting = submitting.clone();
            let error = error.clone();
            let navigator = navigator.clone();

            spawn_local(async move {
                let res = if let Some(sid) = edit_id {
                    let req = ScraperUpdateRequest {
                        name: Some(name_val),
                        scraper_type: Some(stype_val),
                        content_type: Some(ctype_val),
                        url_pattern: Some(pat_val),
                        name_path: Some(npath_val),
                        image_path: Some(ipath_val),
                        price_path: Some(ppath_val),
                        headers: Some(hdrs_val),
                        data_paths: Some(paths_val),
                    };
                    api::update_scraper(&sid, &req).await
                } else {
                    let req = ScraperCreateRequest {
                        name: name_val,
                        scraper_type: stype_val,
                        content_type: ctype_val,
                        url_pattern: if pat_val.trim().is_empty() {
                            None
                        } else {
                            Some(pat_val)
                        },
                        name_path: if npath_val.trim().is_empty() {
                            None
                        } else {
                            Some(npath_val)
                        },
                        image_path: if ipath_val.trim().is_empty() {
                            None
                        } else {
                            Some(ipath_val)
                        },
                        price_path: if ppath_val.trim().is_empty() {
                            None
                        } else {
                            Some(ppath_val)
                        },
                        headers: hdrs_val,
                        data_paths: paths_val,
                    };
                    api::create_scraper(&req).await
                };

                match res {
                    Ok(_) => navigator.push(&Route::Scrapers),
                    Err(err) => {
                        error.set(Some(err));
                        submitting.set(false);
                    }
                }
            });
        })
    };

    html! {
        <AppLayout title={if is_edit { "Edit Scraper" } else { "Add Scraper" }}>
            <div class="page-content">
                <div class="page-header">
                    <h1>{ if is_edit { "Edit Scraper" } else { "Add Scraper" } }</h1>
                    <Link<Route> to={Route::Scrapers} classes="btn btn-secondary">
                        {"Back to Scrapers"}
                    </Link<Route>>
                </div>

                if let Some(ref err) = *error {
                    <div class="alert alert-error">{ err }</div>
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
                            <h3>{"Custom HTTP Headers"}</h3>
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
                            <h3>{"Data Paths"}</h3>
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
        </AppLayout>
    }
}
