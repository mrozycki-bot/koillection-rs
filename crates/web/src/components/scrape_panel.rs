use koillection_shared::{is_web_address, ScrapeRequest, ScrapeResultDto, ScraperDto};
use wasm_bindgen_futures::spawn_local;
use web_sys::{File, HtmlInputElement, HtmlSelectElement};
use yew::prelude::*;

use crate::api;
use crate::logic::url_pattern::url_matches_pattern;

#[derive(Properties, PartialEq)]
pub struct ScrapePanelProps {
    pub scraper_type: AttrValue,
    pub on_scraped: Callback<ScrapeResultDto>,
    /// Address that the entry was scraped from.
    pub scraped_from_url: Option<String>,
}

#[function_component(ScrapePanel)]
pub fn scrape_panel(props: &ScrapePanelProps) -> Html {
    let scrapers = use_state(Vec::<ScraperDto>::new);
    let expanded = use_state(|| false);
    let selected_scraper_id = use_state(String::new);
    let mode_file = use_state(|| false);
    let url = use_state(String::new);
    let selected_file = use_state(|| None::<File>);
    let scrap_name = use_state(|| true);
    let scrap_image = use_state(|| true);
    let scrap_price = use_state(|| true);
    let loading = use_state(|| false);
    let error = use_state(|| None::<String>);
    let success = use_state(|| false);
    let warnings = use_state(Vec::<String>::new);

    {
        let scraper_type = props.scraper_type.to_string();
        let scrapers = scrapers.clone();
        let selected_scraper_id = selected_scraper_id.clone();

        use_effect_with(scraper_type, move |st| {
            let st = st.clone();
            spawn_local(async move {
                if let Ok(list) = api::fetch_scrapers(Some(&st)).await {
                    if let Some(first) = list.first() {
                        if selected_scraper_id.is_empty() {
                            selected_scraper_id.set(first.id.clone());
                        }
                    }
                    scrapers.set(list);
                }
            });
            || ()
        });
    }

    if scrapers.is_empty() {
        return html! {};
    }

    let on_toggle = {
        let expanded = expanded.clone();
        Callback::from(move |_| expanded.set(!*expanded))
    };

    let on_scraper_change = {
        let selected_scraper_id = selected_scraper_id.clone();
        Callback::from(move |e: Event| {
            selected_scraper_id.set(e.target_unchecked_into::<HtmlSelectElement>().value());
        })
    };

    let on_url_input = {
        let url = url.clone();
        let scrapers = scrapers.clone();
        let selected_scraper_id = selected_scraper_id.clone();
        Callback::from(move |e: InputEvent| {
            let val = e.target_unchecked_into::<HtmlInputElement>().value();
            // Auto-select scraper whose urlPattern matches the entered URL
            for s in scrapers.iter() {
                if let Some(ref pat) = s.url_pattern {
                    if url_matches_pattern(&val, pat) {
                        selected_scraper_id.set(s.id.clone());
                        break;
                    }
                }
            }
            url.set(val);
        })
    };

    let on_file_change = {
        let selected_file = selected_file.clone();
        Callback::from(move |e: Event| {
            let input: HtmlInputElement = e.target_unchecked_into();
            let file = input.files().and_then(|list| list.get(0));
            selected_file.set(file);
        })
    };

    let on_scrape = {
        let selected_scraper_id = selected_scraper_id.clone();
        let mode_file = mode_file.clone();
        let url = url.clone();
        let selected_file = selected_file.clone();
        let scrap_name = scrap_name.clone();
        let scrap_image = scrap_image.clone();
        let scrap_price = scrap_price.clone();
        let loading = loading.clone();
        let error = error.clone();
        let success = success.clone();
        let warnings = warnings.clone();
        let on_scraped = props.on_scraped.clone();

        Callback::from(move |_| {
            let sid = (*selected_scraper_id).clone();
            if sid.is_empty() {
                error.set(Some("Please select a scraper.".to_string()));
                return;
            }
            let is_file = *mode_file;
            let url_val = (*url).clone();
            let file_opt = (*selected_file).clone();
            let do_name = *scrap_name;
            let do_image = *scrap_image;
            let do_price = *scrap_price;
            let loading = loading.clone();
            let error = error.clone();
            let success = success.clone();
            let warnings = warnings.clone();
            let on_scraped = on_scraped.clone();

            loading.set(true);
            error.set(None);
            success.set(false);
            warnings.set(Vec::new());

            spawn_local(async move {
                let res = if is_file {
                    match file_opt {
                        Some(ref f) => api::scrape_file(&sid, f, do_name, do_image, do_price).await,
                        None => Err("Please choose an HTML or JSON file to scrape.".to_string()),
                    }
                } else if url_val.trim().is_empty() {
                    Err("Please enter a URL to scrape.".to_string())
                } else {
                    let req = ScrapeRequest {
                        url: Some(url_val),
                        scrap_name: Some(do_name),
                        scrap_image: Some(do_image),
                        scrap_price: Some(do_price),
                        data_path_ids: None,
                        download_image: Some(true),
                    };
                    api::scrape_url(&sid, &req).await
                };

                match res {
                    Ok(result) => {
                        success.set(true);
                        warnings.set(result.warnings.clone());
                        on_scraped.emit(result);
                    }
                    Err(err) => {
                        error.set(Some(err));
                    }
                }
                loading.set(false);
            });
        })
    };

    let is_wish = props.scraper_type == "wish";

    html! {
        <div class="card scrape-panel-card" data-testid="scrape-panel-wrapper">
            <div class="scrape-panel-header">
                <button
                    type="button"
                    class="btn btn-secondary btn-sm"
                    data-testid="scrape-toggle-btn"
                    onclick={on_toggle}
                >
                    { if *expanded { "Hide Scraper" } else { "Scrape from URL or File" } }
                </button>
            </div>

            if *expanded {
                <div class="scrape-panel-body" data-testid="scrape-panel">
                    if let Some(ref err) = *error {
                        <div class="alert alert-error" data-testid="scrape-error">{ err }</div>
                    }
                    if *success {
                        <div class="alert alert-success" data-testid="scrape-success">
                            {"Scraped fields applied to form."}
                        </div>
                    }
                    { for warnings.iter().map(|warning| html! {
                        <div class="alert-warning" role="status" data-testid="scrape-warning">{ warning }</div>
                    }) }
                    if let Some(ref address) = props.scraped_from_url {
                        <p data-testid="scraped-from-url">
                            {"Scraped from: "}
                            if is_web_address(address) {
                                <a href={address.clone()} target="_blank" rel="noopener noreferrer">
                                    { address }
                                </a>
                            } else {
                                { address }
                            }
                        </p>
                    }

                    <div class="form-group">
                        <label>{"Scraper"}</label>
                        <select
                            data-testid="scrape-scraper-select"
                            value={(*selected_scraper_id).clone()}
                            onchange={on_scraper_change}
                        >
                            { for scrapers.iter().map(|s| {
                                html! {
                                    <option
                                        key={s.id.clone()}
                                        value={s.id.clone()}
                                        selected={*selected_scraper_id == s.id}
                                    >
                                        { &s.name }
                                    </option>
                                }
                            }) }
                        </select>
                    </div>

                    <div class="scrape-mode-tabs">
                        <button
                            type="button"
                            class={if !*mode_file { "btn btn-primary btn-sm" } else { "btn btn-secondary btn-sm" }}
                            data-testid="scrape-mode-url"
                            onclick={{
                                let mode_file = mode_file.clone();
                                Callback::from(move |_| mode_file.set(false))
                            }}
                        >
                            {"From URL"}
                        </button>
                        <button
                            type="button"
                            class={if *mode_file { "btn btn-primary btn-sm" } else { "btn btn-secondary btn-sm" }}
                            data-testid="scrape-mode-file"
                            onclick={{
                                let mode_file = mode_file.clone();
                                Callback::from(move |_| mode_file.set(true))
                            }}
                        >
                            {"From File"}
                        </button>
                    </div>

                    if *mode_file {
                        <div class="form-group">
                            <label>{"HTML or JSON File"}</label>
                            <input
                                type="file"
                                data-testid="scrape-file-input"
                                onchange={on_file_change}
                            />
                        </div>
                    } else {
                        <div class="form-group">
                            <label>{"URL"}</label>
                            <input
                                type="url"
                                data-testid="scrape-url-input"
                                placeholder="https://example.com/item/123"
                                value={(*url).clone()}
                                oninput={on_url_input}
                            />
                        </div>
                    }

                    <div class="scrape-options-row">
                        <label class="checkbox-label">
                            <input
                                type="checkbox"
                                checked={*scrap_name}
                                onchange={{
                                    let scrap_name = scrap_name.clone();
                                    Callback::from(move |e: Event| {
                                        scrap_name.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                    })
                                }}
                            />
                            {" Scrape Name"}
                        </label>
                        <label class="checkbox-label">
                            <input
                                type="checkbox"
                                checked={*scrap_image}
                                onchange={{
                                    let scrap_image = scrap_image.clone();
                                    Callback::from(move |e: Event| {
                                        scrap_image.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                    })
                                }}
                            />
                            {" Scrape Image"}
                        </label>
                        if is_wish {
                            <label class="checkbox-label">
                                <input
                                    type="checkbox"
                                    checked={*scrap_price}
                                    onchange={{
                                        let scrap_price = scrap_price.clone();
                                        Callback::from(move |e: Event| {
                                            scrap_price.set(e.target_unchecked_into::<HtmlInputElement>().checked());
                                        })
                                    }}
                                />
                                {" Scrape Price"}
                            </label>
                        }
                    </div>

                    <div class="form-actions">
                        <button
                            type="button"
                            class="btn btn-primary btn-sm"
                            data-testid="scrape-submit-btn"
                            disabled={*loading}
                            onclick={on_scrape}
                        >
                            { if *loading { "Scraping..." } else { "Scrape" } }
                        </button>
                    </div>
                </div>
            }
        </div>
    }
}
