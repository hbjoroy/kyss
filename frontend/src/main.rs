mod app;
mod components;
mod journey;
mod pages;
mod storage;

fn main() {
    leptos::mount::mount_to_body(app::App);
}
