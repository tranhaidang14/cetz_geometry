pub mod app;
pub mod cetz_import;
mod constants;
mod export;
mod geometry;
pub mod models;
mod render;
mod state;
mod style;

pub fn run() {
    yew::Renderer::<app::App>::new().render();
}
