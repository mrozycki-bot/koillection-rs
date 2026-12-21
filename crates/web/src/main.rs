mod api;
mod app;
mod auth;
mod components;
mod pages;
mod router;

fn main() {
    yew::Renderer::<app::App>::new().render();
}
