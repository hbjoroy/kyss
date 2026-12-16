use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local_scoped_with_cancellation;
use leptos_router::components::*;
use leptos_router::hooks::use_location;
use leptos_router::path;

use crate::components::icon::Icon;
use crate::components::trip_detail_view::{FullTripViewSignal, TripDetailView};
use crate::pages;
use crate::storage::AppDataSignal;

#[derive(Clone, Copy)]
pub struct Clock(pub ReadSignal<i64>);

fn clock_label(ms: i64) -> String {
    let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ms as f64));
    let day = [
        "Søndag", "Måndag", "Tysdag", "Onsdag", "Torsdag", "Fredag", "Laurdag",
    ][d.get_day() as usize];
    format!("{day} kl. {:02}:{:02}", d.get_hours(), d.get_minutes())
}

#[component]
fn AppHeader() -> impl IntoView {
    let location = use_location();
    let compact = move || location.pathname.with(|path| path != "/");
    let clock = expect_context::<Clock>();
    let label = Memo::new(move |_| clock_label(clock.0.get()));

    view! {
        <header class="app-header" class:compact=compact>
            <div class="skyline" aria-hidden="true">
                <div class="sun"></div><div class="mountains"></div><div class="mountains near"></div>
                <div class="wharf">{(0..8).map(|_|view!{ <i></i> }).collect_view()}</div>
                <div class="harbour"></div>
            </div>
            <a href="/" class="logo" aria-label="Kyss – framsida">
                <Icon name="back" />"Kyss"
            </a>
            <div class="day">{label}</div>
        </header>
    }
}

#[component]
pub fn App() -> impl IntoView {
    provide_context(AppDataSignal::new());
    let full_trip = FullTripViewSignal(RwSignal::new(None));
    provide_context(full_trip);
    crate::components::transit::install();
    let (now, set_now) = signal(js_sys::Date::now() as i64);
    provide_context(Clock(now));
    spawn_local_scoped_with_cancellation(async move {
        loop {
            TimeoutFuture::new(5000).await;
            if !document().hidden() {
                set_now.set(js_sys::Date::now() as i64);
            }
        }
    });

    view! {
        <Router>
            <AppHeader />
            <main>
                <Routes fallback=|| view! { <p>"Fann ikkje sida"</p> }>
                    <Route path=path!("/") view=pages::home::HomePage />
                    <Route path=path!("/search") view=pages::search::SearchPage />
                    <Route path=path!("/trip-type/new") view=pages::trip_type::TripTypeNewPage />
                    <Route path=path!("/trip-type/:id") view=pages::trip_type::TripTypeEditPage />
                </Routes>
            </main>
            {move || full_trip.0.get().map(|pattern| view! { <TripDetailView pattern=pattern /> })}
            <crate::components::transit::Explorer />
        </Router>
    }
}
