mod api;
mod app;
mod auth;
mod branding;
mod components;
mod formats;
mod i18n;
mod logic;
mod navigation;
mod pages;
mod router;

fn main() {
    yew::Renderer::<app::App>::new().render();
}
