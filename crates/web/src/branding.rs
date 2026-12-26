use koillection_shared::PublicConfigDto;
use wasm_bindgen_futures::spawn_local;
use yew::prelude::*;

use crate::api;
use crate::auth::AuthContext;

#[derive(Clone, PartialEq)]
pub struct BrandingContext {
    pub config: PublicConfigDto,
    pub refresh: Callback<()>,
}

#[derive(Properties, PartialEq)]
pub struct BrandingProviderProps {
    pub children: Children,
}

#[function_component(BrandingProvider)]
pub fn branding_provider(props: &BrandingProviderProps) -> Html {
    let auth = use_context::<AuthContext>().expect("AuthContext must be provided");
    let config = use_state(PublicConfigDto::default);
    let reload_tick = use_state(|| 0u32);

    let refresh = {
        let reload_tick = reload_tick.clone();
        Callback::from(move |()| {
            reload_tick.set((*reload_tick).wrapping_add(1));
        })
    };

    {
        let config = config.clone();
        use_effect_with(*reload_tick, move |_| {
            spawn_local(async move {
                if let Ok(public_cfg) = api::fetch_public_config().await {
                    config.set(public_cfg);
                }
            });
            || ()
        });
    }

    let user_theme = auth
        .user
        .as_ref()
        .map(|u| u.theme.clone())
        .unwrap_or_else(|| "browser".to_string());

    {
        let cfg = (*config).clone();
        let theme = user_theme.clone();
        use_effect_with((cfg, theme), |(cfg, theme)| {
            apply_branding_to_dom(cfg, theme);
            || ()
        });
    }

    let ctx = BrandingContext {
        config: (*config).clone(),
        refresh,
    };

    if let Some(ref info) = config.legacy_db_incompatible {
        return html! {
            <ContextProvider<BrandingContext> context={ctx}>
                <div
                    data-testid="legacy-db-incompatible"
                    style="min-height: 100vh; display: flex; align-items: center; justify-content: center; padding: 2rem; background: var(--bg); color: var(--ink);"
                >
                    <div
                        style="max-width: 38rem; width: 100%; background: var(--raised); border: 1px solid var(--line); border-radius: 0.75rem; padding: 2rem; box-shadow: var(--shadow);"
                    >
                        <h1 style="margin: 0 0 1rem 0; font-size: 1.5rem; font-weight: 700; color: var(--danger);">
                            { "Database Upgrade Required" }
                        </h1>
                        <p style="margin: 0 0 1rem 0; line-height: 1.6;">
                            { "This Koillection database is from an older version than koillection-rs can directly migrate. Your database was left completely untouched." }
                        </p>
                        <div
                            style="background: var(--soft); border-radius: 0.5rem; padding: 1rem; margin: 0 0 1.25rem 0; font-size: 0.925rem; line-height: 1.6;"
                        >
                            <div>
                                <strong>{ "Detected Koillection version: " }</strong>
                                <span>{ &info.detected_version }</span>
                            </div>
                            {
                                if let Some(ref migration) = info.detected_migration {
                                    html! {
                                        <div style="word-break: break-all;">
                                            <strong>{ "Detected migration: " }</strong>
                                            <code>{ migration }</code>
                                        </div>
                                    }
                                } else {
                                    html! {}
                                }
                            }
                            <div>
                                <strong>{ "Minimum supported version: " }</strong>
                                <span>{ format!("{} ({})", info.minimum_version, info.minimum_migration) }</span>
                            </div>
                        </div>
                        <p style="margin: 0; line-height: 1.6;">
                            { format!(
                                "To proceed, start your existing Koillection instance upgraded to version {} or newer (such as the latest 1.9.x release) so it can run its database migrations. Once that completes, you can switch back to koillection-rs.",
                                info.minimum_version
                            ) }
                        </p>
                    </div>
                </div>
            </ContextProvider<BrandingContext>>
        };
    }

    html! {
        <ContextProvider<BrandingContext> context={ctx}>
            { for props.children.iter() }
        </ContextProvider<BrandingContext>>
    }
}

fn apply_branding_to_dom(cfg: &PublicConfigDto, user_theme: &str) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };

    let is_dark = match user_theme {
        "dark" => true,
        "light" => false,
        _ => window
            .match_media("(prefers-color-scheme: dark)")
            .ok()
            .flatten()
            .map(|mql| mql.matches())
            .unwrap_or(false),
    };

    if let Some(root) = document.document_element() {
        let theme_attr = if is_dark { "dark" } else { "light" };
        let _ = root.set_attribute("data-theme", theme_attr);
        let class_name = if is_dark { "theme-dark" } else { "theme-light" };
        let _ = root.set_attribute("class", class_name);
    }

    inject_style_tag(
        &document,
        "koi-custom-light-css",
        if !is_dark {
            cfg.custom_light_theme_css.as_deref()
        } else {
            None
        },
    );
    inject_style_tag(
        &document,
        "koi-custom-dark-css",
        if is_dark {
            cfg.custom_dark_theme_css.as_deref()
        } else {
            None
        },
    );
}

fn inject_style_tag(document: &web_sys::Document, id: &str, css: Option<&str>) {
    if let Some(existing) = document.get_element_by_id(id) {
        match css {
            Some(content) if !content.trim().is_empty() => {
                existing.set_text_content(Some(content));
            }
            _ => {
                existing.remove();
            }
        }
        return;
    }

    let Some(content) = css.filter(|c| !c.trim().is_empty()) else {
        return;
    };
    let Some(head) = document.head() else {
        return;
    };
    if let Ok(style_el) = document.create_element("style") {
        let _ = style_el.set_attribute("id", id);
        style_el.set_text_content(Some(content));
        let _ = head.append_child(&style_el);
    }
}

/// Shows the name of the page and of the app in the tab of the browser.
#[hook]
pub fn use_document_title(title: &AttrValue) {
    let branding = use_context::<BrandingContext>().expect("BrandingContext must be provided");
    let text = format!("{title} · {}", branding.config.app_name);
    use_effect_with(text, |text| gloo_utils::document().set_title(text));
}
