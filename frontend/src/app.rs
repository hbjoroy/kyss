use crate::i18n as msg;
use gloo_timers::future::TimeoutFuture;
use leptos::prelude::*;
use leptos::task::spawn_local_scoped_with_cancellation;
use leptos_router::components::*;
use leptos_router::hooks::use_location;
use leptos_router::path;

use crate::components::area::{Area, HeaderArea};
use crate::components::icon::Icon;
use crate::components::trip_detail_view::{FullTripViewSignal, TripDetailView};
use crate::pages;
use crate::storage::AppDataSignal;

#[derive(Clone, Copy)]
pub struct Clock(pub ReadSignal<i64>);

fn clock_label(ms: i64, area: Area) -> String {
    use chrono::Datelike;
    let Some(now) = chrono::DateTime::from_timestamp_millis(ms) else {
        return String::new();
    };
    let d = now.with_timezone(&area.zone());
    let day = [
        msg::sunday(),
        msg::monday(),
        msg::tuesday(),
        msg::wednesday(),
        msg::thursday(),
        msg::friday(),
        msg::saturday(),
    ][d.weekday().num_days_from_sunday() as usize];
    msg::clock(day, d.format("%H:%M"))
}

#[component]
fn AppHeader() -> impl IntoView {
    let location = use_location();
    let compact = move || location.pathname.with(|path| path != "/");
    let clock = expect_context::<Clock>();
    let header_area = expect_context::<HeaderArea>().0;
    let abroad = Memo::new(move |_| header_area.get() != Area::Norway);
    let label = Memo::new(move |_| clock_label(clock.0.get(), header_area.get()));

    view! {
        <header class="app-header" class:compact=compact>
            <div class="skyline" aria-hidden="true">
                <Show when=move ||abroad.get() fallback=||view!{
                    <div class="sun"></div><div class="mountains"></div><div class="mountains near"></div>
                    <div class="wharf">{(0..8).map(|_|view!{ <i></i> }).collect_view()}</div>
                }>
                    <div class="london-river"></div>
                    <div class="london-art" inner_html=move ||if header_area.get()==Area::Athens{include_str!("athens.svg")}else{include_str!("london.svg")}></div>
                </Show>
                <div class="harbour"></div>
            </div>
            <a href="/" class="logo" aria-label=msg::home_link()>
                <Icon name="back" />"Kyss"
            </a>
            <div class="day">{label}</div>
        </header>
    }
}

#[component]
pub fn App() -> impl IntoView {
    let app = AppDataSignal::new();
    provide_context(app);
    crate::components::profile::install(app);
    provide_context(HeaderArea(RwSignal::new(Area::start("", None))));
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
                <Routes fallback=|| view! { <p>{msg::not_found()}</p> }>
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn city_clock_updates_the_day_at_midnight() {
        let ms = chrono::DateTime::parse_from_rfc3339("2026-12-31T22:10:00Z")
            .unwrap()
            .timestamp_millis();
        assert_eq!(clock_label(ms, Area::Athens), "Fredag kl. 00:10");
        assert_eq!(clock_label(ms, Area::Norway), "Torsdag kl. 23:10");
        assert_eq!(clock_label(ms, Area::London), "Torsdag kl. 22:10");
    }
}
