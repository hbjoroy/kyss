use crate::components::{
    area::{Area, AreaAccess, AreaSwitch, AthensCredit, AthensGate, Attribution},
    icon::Icon,
    trip_type_card::TripTypeCard,
};
use crate::i18n as msg;
use crate::storage::AppDataSignal;
use leptos::prelude::*;

#[component]
pub fn HomePage() -> impl IntoView {
    let app = expect_context::<AppDataSignal>();
    let editing = RwSignal::new(false);
    let area = RwSignal::new(Area::start("", None));
    let access = AreaAccess::new(area);
    // A phone can cross time zones while the home page is in the background.
    let focus = window_event_listener(leptos::ev::focus, move |_| {
        let selected = Area::start("", None);
        if area.get_untracked() != selected {
            editing.set(false);
            area.set(selected);
        }
    });
    on_cleanup(move || focus.remove());
    // Filter before mounting cards so hidden areas never poll departures.
    let visible = Memo::new(move |_| {
        let selected = area.get();
        app.data.with(|d| {
            d.trip_types
                .iter()
                .filter(|t| selected.contains(t))
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    let has_trips = move || access.allowed() && visible.with(|trips| !trips.is_empty());

    view! {
        <section>
            <div class="row-heading">
                <h1>{move ||if app.data.with(|d|d.trip_types.is_empty()) {msg::find_trip()} else {msg::favourites()}}</h1>
                <Show when=has_trips>
                    <button class="text-button" on:click=move |_| editing.update(|v| *v = !*v)>
                        {move || if editing.get() {
                            view!{ <Icon name="check" />{msg::done()} }
                        } else {
                            view!{ <Icon name="edit" />{msg::edit()} }
                        }}
                    </button>
                </Show>
            </div>
            <AreaSwitch area=area on_change=Callback::new(move |_| editing.set(false)) />
            <AthensGate access=access/>
            <Show when=move ||access.allowed()>
            <Show when=has_trips fallback=move ||view!{
                <div class="welcome">
                    <p>{move ||if app.data.with(|d|d.trip_types.is_empty()) {
                        msg::intro().to_owned()
                    } else {
                        msg::empty_favourites(area.get().label())
                    }}</p>
                    <a class="btn btn-primary" href="/search"><Icon name="search" />{msg::search_trip()}</a>
                    <a class="text-button" href="/trip-type/new">{msg::add_favourite()}</a>
                </div>
            }>
                <div class="favourites">
                    <For each=move ||visible.get()
                        key=|trip| serde_json::to_string(trip).unwrap_or_else(|_|trip.id.clone())
                        children=move |trip| view! { <TripTypeCard trip_type=trip editing=editing /> }
                    />
                </div>
                <Show when=move || editing.get()>
                    <a class="text-button new-favourite" href="/trip-type/new">{msg::add_favourite()}</a>
                </Show>
                <a href="/search" class="btn other-search"><Icon name="search" />{msg::search_another()}</a>
            </Show>
            </Show>
        </section>
        <crate::components::profile::ProfilePanel/>
        <crate::i18n::LanguageSwitch/>
        <Show when=move ||area.get()==Area::Athens && access.allowed()><AthensCredit/></Show>
        <Show when=move ||area.get()==Area::London && has_trips()><Attribution/></Show>
    }
}
