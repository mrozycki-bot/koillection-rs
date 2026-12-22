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

    document.set_title(&cfg.app_name);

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
