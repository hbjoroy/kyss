use crate::components::area::{
    Area, AreaAccess, AreaPicker, AthensCredit, AthensGate, Attribution, BusChoice,
    FavouritePositionNote,
};
use crate::components::transit::{Navigation, Page};
use kyss_shared::{FavouriteOrigin, JourneyOrigin, JourneyResult, Stop, TripType};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos_router::hooks::{use_navigate, use_query_map};
use wasm_bindgen::JsCast;

use crate::components::icon::{Icon, IconPicker};
use crate::components::journey_results::JourneyResults;
use crate::components::stop_search::StopSearch;
use crate::components::time_picker::TimePicker;
use crate::journey::{JourneyScope, current_origin, fetch_journey};
use crate::storage::AppDataSignal;

enum Search {
    Editing,
    Locating(u32),
    Loading,
    Results(JourneyResult),
    Error(String),
}

#[component]
pub fn SearchPage() -> impl IntoView {
    let nav = expect_context::<Navigation>();
    let query_map = use_query_map().get_untracked();

    let mut initial_from_name = query_map.get("from_name").unwrap_or_default();
    let mut initial_from_id = query_map.get("from").unwrap_or_default();
    let trip_type_id = query_map.get("trip_type_id").unwrap_or_default();

    let app_data = expect_context::<AppDataSignal>();
    let active = app_data
        .data
        .with_untracked(|d| d.trip_types.iter().find(|t| t.id == trip_type_id).cloned());
    let opened_here = app_data.take_here(&trip_type_id);
    let saved = active
        .as_ref()
        .filter(|_| initial_from_id.is_empty() && query_map.get("to").is_none());
    let saved_here = saved.is_some_and(|t| t.from_stop == FavouriteOrigin::Here);
    if let Some(from) = saved.and_then(|t| t.from_stop.stop()) {
        initial_from_id.clone_from(&from.id);
        initial_from_name.clone_from(&from.name);
    }
    let (initial_to_id, initial_to_name, initial_area) = match saved {
        Some(trip) => (
            trip.to_stop.id.clone(),
            trip.to_stop.name.clone(),
            Area::of(&trip.to_stop.id),
        ),
        None => (
            query_map.get("to").unwrap_or_default(),
            query_map.get("to_name").unwrap_or_default(),
            Area::start(&initial_from_id, query_map.get("area").as_deref()),
        ),
    };
    let area = RwSignal::new(initial_area);
    let access = AreaAccess::new(area);
    let here = RwSignal::new(saved_here);

    // Keep the original stop metadata for a saved route. Links without a saved
    // favourite supply only stop IDs and labels.
    let initial_stop = |id: &str, name: &str, saved: Option<&Stop>| {
        RwSignal::new((!id.is_empty()).then(|| {
            saved
                .filter(|s| s.id == id)
                .cloned()
                .unwrap_or_else(|| Stop {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    lat: 0.0,
                    lon: 0.0,
                    quay_id: None,
                    category: None,
                })
        }))
    };
    let from_stop = initial_stop(
        &initial_from_id,
        &initial_from_name,
        active.as_ref().and_then(|t| t.from_stop.stop()),
    );
    let to_stop = initial_stop(
        &initial_to_id,
        &initial_to_name,
        active.as_ref().map(|t| &t.to_stop),
    );
    let bus_only = RwSignal::new(
        query_map.get("mode").as_deref() == Some("bus")
            || active.as_ref().is_some_and(|t| t.bus_only),
    );
    let only_bus = move || area.get() != Area::Norway && bus_only.get();
    let active_trip_type = StoredValue::new(active);

    let from_display = RwSignal::new(initial_from_name);
    let to_display = RwSignal::new(initial_to_name);

    let linked_time = query_map.get("date_time").filter(|s| {
        !initial_from_id.is_empty()
            && !initial_to_id.is_empty()
            && chrono::DateTime::parse_from_rfc3339(s).is_ok()
    });
    let from_link = RwSignal::new(linked_time.is_some());
    let selected_time = RwSignal::new(linked_time);
    let min_transfer = RwSignal::new(app_data.data.get_untracked().min_transfer_minutes);

    let accuracy = RwSignal::new(None::<u32>);
    let generation = StoredValue::new(0u32);
    let state = RwSignal::new(Search::Editing);
    let editing = move || state.with(|s| matches!(s, Search::Editing));
    let loading = move || state.with(|s| matches!(s, Search::Loading));
    let locating = move || state.with(|s| matches!(s, Search::Locating(_)));
    let can_search =
        move || (here.get() || from_stop.with(Option::is_some)) && to_stop.with(Option::is_some);
    let save_open = RwSignal::new(false);

    let detail = expect_context::<crate::components::trip_detail_view::FullTripViewSignal>();
    // A revoked session must never leave a previous result visible after
    // the user switches to a public area or a location request completes.
    Effect::new(move |_| {
        if !access.allowed() {
            detail.0.set(None);
            generation.update_value(|id| *id = id.wrapping_add(1));
            state.set(Search::Editing);
            save_open.set(false);
            accuracy.set(None);
        }
    });
    let do_search = move || {
        let Some(to) = to_stop.get_untracked() else {
            return;
        };
        let from = from_stop.get_untracked();
        let from_label = from
            .as_ref()
            .filter(|s| s.id.starts_with(kyss_shared::places::NORWAY))
            .map(|s| s.name.clone());
        let use_position = here.get_untracked();
        if !use_position && from.is_none() {
            return;
        }
        let selected = area.get_untracked();
        if selected != Area::of(&to.id) {
            state.set(Search::Error("Vel eit reisemål i same reiseområde.".into()));
            return;
        }
        let time = selected_time.get_untracked();
        let minimum = min_transfer.get_untracked();
        let bus = selected != Area::Norway && bus_only.get_untracked();
        save_open.set(false);
        accuracy.set(None);
        let attempt = generation.get_value().wrapping_add(1);
        generation.set_value(attempt);
        state.set(if use_position {
            Search::Locating(attempt)
        } else {
            Search::Loading
        });
        spawn_local(async move {
            let origin = if use_position {
                let fix = current_origin(selected).await;
                // A late permission response must never send coordinates after
                // leaving, cancelling or starting a new search.
                if state.try_with_untracked(|s| matches!(s,Search::Locating(id) if *id == attempt))
                    != Some(true)
                {
                    return;
                }
                match fix {
                    Ok((origin, metres)) => {
                        accuracy.set(Some(metres));
                        state.set(Search::Loading);
                        origin
                    }
                    Err(err) => {
                        state.set(Search::Error(err));
                        return;
                    }
                }
            } else if let Some(stop) = from {
                JourneyOrigin::Stop(stop.id)
            } else {
                return;
            };
            let response = fetch_journey(
                origin,
                &to.id,
                time.as_deref(),
                minimum,
                bus,
                JourneyScope::Search,
            )
            .await;
            if generation.try_get_value() != Some(attempt) {
                return;
            }
            state.try_set(match response {
                Ok(mut result) => {
                    // Entur labels coordinate endpoints "Origin" and "Destination".
                    for trip in &mut result.trip_patterns {
                        if let Some(label) = &from_label
                            && let Some(leg) = trip
                                .legs
                                .first_mut()
                                .filter(|l| l.mode == kyss_shared::TransportMode::Foot)
                        {
                            leg.from_name.clone_from(label);
                            leg.from_id = None;
                        }
                        if to.id.starts_with(kyss_shared::places::NORWAY)
                            && let Some(leg) = trip
                                .legs
                                .last_mut()
                                .filter(|l| l.mode == kyss_shared::TransportMode::Foot)
                        {
                            leg.to_name.clone_from(&to.name);
                            leg.to_id = None;
                        }
                    }
                    Search::Results(result)
                }
                Err(err) => Search::Error(err),
            });
        });
    };

    if (!initial_from_id.is_empty() || (here.get_untracked() && opened_here))
        && !initial_to_id.is_empty()
    {
        if initial_area == Area::Athens {
            let pending = StoredValue::new(true);
            Effect::new(move |_| {
                if !pending.get_value() {
                    return;
                }
                if area.get() != Area::Athens {
                    pending.set_value(false);
                } else if access.allowed() {
                    pending.set_value(false);
                    do_search();
                }
            });
        } else {
            do_search();
        }
    }

    let swap_stops = move |_| {
        if here.get_untracked() {
            return;
        }
        let from = from_stop.get_untracked();
        let to = to_stop.get_untracked();
        from_display.set(to.as_ref().map(|s| s.name.clone()).unwrap_or_default());
        to_display.set(from.as_ref().map(|s| s.name.clone()).unwrap_or_default());
        from_stop.set(to);
        to_stop.set(from);
        if !state.with_untracked(|s| matches!(s, Search::Editing)) {
            do_search();
        }
    };

    let unchanged = move || {
        active_trip_type.with_value(|active| {
            active.as_ref().is_some_and(|trip| {
                only_bus() == trip.bus_only
                    && match &trip.from_stop {
                        FavouriteOrigin::Here => here.get(),
                        FavouriteOrigin::Stop(saved) => {
                            !here.get()
                                && from_stop.with(|s| s.as_ref().is_some_and(|s| s.id == saved.id))
                        }
                    }
                    && to_stop.with(|s| s.as_ref().is_some_and(|s| s.id == trip.to_stop.id))
            })
        })
    };
    let heading = move || {
        if unchanged() {
            active_trip_type
                .get_value()
                .map(|t| t.name)
                .unwrap_or_default()
        } else {
            "Avgangar".into()
        }
    };

    view! {
        <div class="search-page">
            <div class="row-heading search-nav">
                <a class="text-button" href="/"><Icon name="back" />"Framsida"</a>
                <Show when=move ||access.allowed() && !editing() && !unchanged()>
                    <button class="text-button" on:click=move |_|save_open.update(|v|*v = !*v)>
                        <Icon name="star" />{move || if save_open.get() { "Lukk" } else { "Lagre" }}
                    </button>
                </Show>
            </div>
            <div class="search-form" hidden=move || !editing() && access.allowed()>
                <AreaPicker area=area here=here from=from_stop to=to_stop origin=from_display destination=to_display time=selected_time />
                <AthensGate access=access/>
                <div hidden=move ||!access.allowed()>
                <div class="stop-fields">
                    <div class="stop-fields-inputs">
                        <StopSearch area=area bus_only=bus_only label="Frå" here=here selection=from_stop display_value=from_display opposite_stop=to_stop />
                        <StopSearch area=area bus_only=bus_only label="Til" selection=to_stop display_value=to_display opposite_stop=from_stop />
                    </div>
                    <button class="swap-btn" hidden=move ||here.get() on:click=swap_stops disabled=move || !can_search() aria-label="Snu reisa">
                        <Icon name="swap" />
                    </button>
                </div>
                {move || (area.get()!=Area::Norway && to_stop.with(Option::is_none))
                    .then(||from_stop.get()).flatten().filter(|s|s.id.starts_with(kyss_shared::london::STOP)||s.id.starts_with(kyss_shared::athens::STOP)).map(|stop|view!{
                        <button type="button" class="text-button live-board" on:click=move |_|nav.open(Page::Stop(stop.id.clone()))>
                            {if area.get()==Area::Athens{"Sjå avgangar frå "}else{"Sjå sanntid frå "}}{stop.name}
                        </button>
                    })}
                <Show when=move ||here.get()>
                    <p class="position-note">{move || format!("Når du søkjer, deler Kyss posisjonen din med {} éin gong.",area.get().provider())}</p>
                </Show>
                <BusChoice area=area bus_only=bus_only />
                {move ||view!{<TimePicker selected_time=selected_time area=area.get() />}}
                <Show when=move ||area.get()==Area::Norway fallback=move ||view!{
                    <p class="area-note">{move ||if area.get()==Area::Athens {"Lokal tid i Aten · Søk med greske eller latinske bokstavar"}else{"London-tid · TfL reknar ut bytetida"}}</p>
                }>
                    <TransferGap min_transfer=min_transfer />
                </Show>
                <button class="btn btn-primary search-btn" on:click=move |_|do_search() disabled=move || !can_search()>
                    "Vis avgangar"
                </button>
                </div>
            </div>
            <Show when=move ||access.allowed() && !editing()>
                <div class="search-summary">
                    <div class="row-heading search-title">
                        <h1>{heading}</h1>
                        <button class="text-button" disabled=loading on:click=move |_| {
                            // The picker only supports now or the next occurrence of a time.
                            if from_link.get_untracked() {
                                selected_time.set(None);
                                from_link.set(false);
                            }
                            state.set(Search::Editing);
                            save_open.set(false);
                        }>"Endre søk"</button>
                    </div>
                    <div class="route-row">
                        <div class="route-labels">
                            <div><span>"Frå"</span>
                                <Show when=move ||here.get() fallback=move ||view!{<Endpoint stop=from_stop name=from_display />}>
                                    <strong>"Her eg er"{move ||accuracy.get().map(|m|format!(" · ±{m} m"))}</strong>
                                </Show>
                            </div>
                            <div><span>"Til"</span><Endpoint stop=to_stop name=to_display /></div>
                        </div>
                        <button class="text-button" hidden=move ||here.get() disabled=loading on:click=swap_stops
                            aria-label="Snu reisa" title="Snu reisa">
                            <Icon name="swap" /><span>"Snu reisa"</span>
                        </button>
                    </div>
                </div>
                <Show when=move || save_open.get()>
                    <SaveFavourite here=here.get() from=from_stop to=to_stop bus_only=only_bus() active=active_trip_type open=save_open />
                </Show>
                <Show when=move ||area.get()==Area::London>
                    <p class="area-note">{move ||if only_bus() {"Berre buss · London-tid · Trykk på eit stopp for sanntid"}else{"London-tid · Trykk på eit stopp for sanntid"}}</p>
                </Show>
                <Show when=move ||area.get()==Area::Athens>
                    <p class="area-note">{move ||if only_bus(){"Berre buss · Aten-tid"}else{"Aten-tid · Rettleiande tider for metro og trikk. Sjekk siste avgang hos STASY."}}</p>
                </Show>
                <div class="row-heading departure-heading">
                    <span>{move || selected_time.get()
                        .and_then(|iso| chrono::DateTime::parse_from_rfc3339(&iso).ok())
                        .map(|d| d.format("Frå %d.%m. kl. %H:%M").to_string())
                        .unwrap_or_else(||"Neste avgangar".to_string())}</span>
                    <button class="text-button" disabled=move ||loading() || locating() on:click=move |_|do_search()>{move ||if here.get() {"Oppdater posisjon"}else{"Oppdater"}}</button>
                </div>
                <Show when=move || from_link.get() && selected_time.get()
                    .as_deref().and_then(crate::journey::timestamp)
                    .is_some_and(|ms| ms < js_sys::Date::now() as i64)>
                    <p class="past-search">"Tidlegare avgangar med dei meldingane som er tilgjengelege no."</p>
                </Show>
            </Show>

            <Show when=move ||access.allowed()>
            {move || state.with(|s| match s {
                Search::Editing => ().into_any(),
                Search::Locating(_) => view! { <p role="status" class="no-results">"Finn posisjonen din …"</p> }.into_any(),
                Search::Loading => view! { <p role="status" class="no-results">"Hentar avgangar …"</p> }.into_any(),
                Search::Error(err) => view! { <p role="alert" class="error-message">{err.clone()}</p> }.into_any(),
                Search::Results(result) => {
                    let stops = if area.get_untracked()==Area::Norway && selected_time.get_untracked().is_none() {
                        from_stop.get_untracked().zip(to_stop.get_untracked()).filter(|(from,to)|!kyss_shared::places::is_place(&from.id) && !kyss_shared::places::is_place(&to.id)).map(|(from,to)|(from.id,to.id))
                    } else { None };
                    view! { <JourneyResults result=result.clone() stops=stops /> }.into_any()
                },
            })}
            <Show when=move ||area.get()==Area::London><Attribution/></Show>
            <Show when=move ||area.get()==Area::Athens><AthensCredit/></Show>
            </Show>
        </div>
    }
}

#[component]
fn Endpoint(stop: RwSignal<Option<Stop>>, name: RwSignal<String>) -> impl IntoView {
    let nav = expect_context::<Navigation>();
    view! {
        <Show when=move ||stop.with(|s|s.as_ref().is_some_and(|s|!kyss_shared::places::is_place(&s.id)))
            fallback=move ||view!{<strong>{move ||name.get()}</strong>}>
            <button class="stop-link" on:click=move |_|if let Some(point)=stop.get_untracked(){nav.open(Page::Stop(point.id))}>{move ||name.get()}</button>
        </Show>
    }
}

#[component]
fn SaveFavourite(
    here: bool,
    from: RwSignal<Option<Stop>>,
    to: RwSignal<Option<Stop>>,
    active: StoredValue<Option<TripType>>,
    bus_only: bool,
    open: RwSignal<bool>,
) -> impl IntoView {
    let app = expect_context::<AppDataSignal>();
    let selected_area = to.with_untracked(|s| s.as_ref().map_or(Area::Norway, |s| Area::of(&s.id)));
    let name = RwSignal::new(String::new());
    let icon = RwSignal::new("🚌".to_owned());
    let navigate = use_navigate();
    let submit = move |replace: bool| {
        let origin = FavouriteOrigin::selected(here, from.get_untracked());
        let (Some(from), Some(to)) = (origin, to.get_untracked()) else {
            return;
        };
        let saved_area = Area::of(&to.id);
        if replace {
            let Some(old) = active.get_value() else {
                return;
            };
            app.data.update(|d| {
                if let Some(saved) = d.trip_types.iter_mut().find(|s| s.id == old.id) {
                    saved.from_stop = from;
                    saved.to_stop = to;
                    saved.bus_only = bus_only;
                }
            });
        } else {
            let name = name.get_untracked().trim().to_owned();
            if name.is_empty() {
                return;
            }
            let trip = TripType {
                id: format!("tt-{}", js_sys::Date::now() as u64),
                name,
                icon: icon.get_untracked(),
                from_stop: from,
                to_stop: to,
                line_preferences: vec![],
                bus_only,
            };
            app.data.update(|d| d.trip_types.push(trip));
        }
        saved_area.remember();
        navigate("/", Default::default());
    };
    let replace = submit.clone();
    view! {
        <div class="save-form">
            <label for="fav-name">"Ny favoritt"</label>
            <input class="save-name-input" id="fav-name" placeholder=if here {"Til dømes «Til hotellet»"} else {"Til dømes «Til jobb»"} bind:value=name />
            {here.then(||view!{<FavouritePositionNote area=selected_area />})}
            <IconPicker icon=icon />
            <div class="save-actions">
                <button class="btn btn-primary" disabled=move ||name.get().trim().is_empty()
                    on:click=move |_|submit(false)>"Lagre"</button>
                <button class="btn btn-secondary" on:click=move |_|open.set(false)>"Avbryt"</button>
            </div>
            {active.get_value().map(|t| view!{
                <button class="text-button" on:click=move |_|replace(true)>{format!("Oppdater «{}»", t.name)}</button>
            })}
        </div>
    }
}

#[component]
fn TransferGap(min_transfer: RwSignal<u32>) -> impl IntoView {
    let app_data = expect_context::<crate::storage::AppDataSignal>();

    let on_change = move |ev: web_sys::Event| {
        let target = ev.target().unwrap();
        let input: web_sys::HtmlInputElement = target.dyn_into().unwrap();
        if let Ok(val) = input.value().parse::<u32>() {
            min_transfer.set(val);
            app_data.data.update(|d| d.min_transfer_minutes = val);
        }
    };

    view! {
        <div class="transfer-gap">
            <label>"Minste bytetid"</label>
            <div class="transfer-gap-control">
                <input
                    type="range" aria-label="Minste bytetid"
                    min="0"
                    max="20"
                    step="1"
                    prop:value=min_transfer
                    on:input=on_change
                />
                <span class="transfer-gap-value">{move || format!("{} min", min_transfer.get())}</span>
            </div>
        </div>
    }
}
