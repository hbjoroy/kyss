mod app;
mod components;
mod i18n;
mod journey;
mod pages;
mod storage;

fn main() {
    i18n::init();
    leptos::mount::mount_to_body(app::App);
}
