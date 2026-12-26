use yew::prelude::*;

use super::icon::view_logo;
use crate::branding::{use_document_title, BrandingContext};

/// Logo and name of the app, as the administrator has set them.
#[function_component(Brand)]
pub fn brand() -> Html {
    let branding = use_context::<BrandingContext>().expect("BrandingContext must be provided");
    html! {
        <>
            if let Some(ref logo) = branding.config.app_logo {
                <img class="logo" src={format!("/{logo}")} alt="" />
            } else {
                { view_logo() }
            }
            <span>{ &branding.config.app_name }</span>
        </>
    }
}

#[derive(Properties, PartialEq)]
pub struct BarePageProps {
    pub title: AttrValue,
    pub children: Html,
}

/// A page without a menu, for people who are not signed in.
#[function_component(BarePage)]
pub fn bare_page(props: &BarePageProps) -> Html {
    use_document_title(&props.title);
    html! {
        <main class="bare">
            <p class="bare-brand"><Brand /></p>
            <div class="bare-card">
                <h1>{ &props.title }</h1>
                { props.children.clone() }
            </div>
        </main>
    }
}
