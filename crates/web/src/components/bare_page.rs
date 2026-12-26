use yew::prelude::*;

use super::icon::view_logo;
use super::page_change::use_page_change;
use crate::branding::{use_document_title, BrandingContext};

/// The logo of the administrator, or that of the app.
#[function_component(Logo)]
pub fn logo() -> Html {
    let branding = use_context::<BrandingContext>().expect("BrandingContext must be provided");
    match branding.config.app_logo {
        Some(ref logo) => html! { <img class="logo" src={format!("/{logo}")} alt="" /> },
        None => view_logo(),
    }
}

/// Logo and name of the app, as the administrator has set them.
#[function_component(Brand)]
pub fn brand() -> Html {
    let branding = use_context::<BrandingContext>().expect("BrandingContext must be provided");
    html! {
        <>
            <Logo />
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
    let main_ref = use_node_ref();
    use_page_change(&main_ref);
    html! {
        <main class="bare" ref={main_ref}>
            <p class="bare-brand"><Brand /></p>
            <div class="bare-card">
                <h1>{ &props.title }</h1>
                { props.children.clone() }
            </div>
        </main>
    }
}
