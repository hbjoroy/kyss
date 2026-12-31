use crate::components::{icon::Icon, trip_type_card::TripTypeCard};
use crate::storage::AppDataSignal;
use leptos::prelude::*;

#[component]
pub fn HomePage() -> impl IntoView {
    let app = expect_context::<AppDataSignal>();
    let editing = RwSignal::new(false);
    let has_trips = move || app.data.with(|d| !d.trip_types.is_empty());

    view! {
        <Show when=has_trips fallback=|| view! {
            <section class="welcome">
                <h1>"Finn ei reise"</h1>
                <p>"Lagre ei reise som favoritt for å sjå neste avgang her."</p>
                <a class="btn btn-primary" href="/search"><Icon name="search" />"Søk etter ei reise"</a>
                <a class="text-button" href="/trip-type/new">"+ Ny favoritt"</a>
            </section>
        }>
            <section>
                <div class="row-heading">
                    <h1>"Favorittar"</h1>
                    <button class="text-button" on:click=move |_| editing.update(|v| *v = !*v)>
                        {move || if editing.get() {
                            view!{ <Icon name="check" />"Ferdig" }
                        } else {
                            view!{ <Icon name="edit" />"Rediger" }
                        }}
                    </button>
                </div>
                <div class="favourites">
                    <For each=move || app.data.with(|d| d.trip_types.clone())
                        key=|trip| trip.id.clone()
                        children=move |trip| view! { <TripTypeCard trip_type=trip editing=editing /> }
                    />
                </div>
                <Show when=move || editing.get()>
                    <a class="text-button new-favourite" href="/trip-type/new">"+ Ny favoritt"</a>
                </Show>
                <a href="/search" class="btn other-search"><Icon name="search" />"Søk etter ei anna reise"</a>
            </section>
        </Show>
        <Show when=move ||app.data.with(|d|d.trip_types.iter().any(|t|t.from_stop.id.starts_with(kyss_shared::london::STOP)))><crate::components::area::Attribution/></Show>
    }
}
