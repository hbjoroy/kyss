use crate::app::Clock;
use crate::components::area::Area;
use crate::components::icon::{FavouriteIcon, Icon};
use crate::i18n as msg;
use crate::journey::{Connection, Departure, DepartureNote, JourneyScope, fetch_journey};
use crate::storage::AppDataSignal;
use gloo_timers::future::TimeoutFuture;
use kyss_shared::{FavouriteOrigin, TripType};
use leptos::prelude::*;
use leptos::task::spawn_local_scoped_with_cancellation;
use leptos_router::hooks::use_navigate;

enum Preview {
    Loading,
    Ready(Vec<Departure>),
    Unavailable,
}

#[component]
fn NextDeparture(from: String, to: String, minimum: u32, bus_only: bool) -> impl IntoView {
    let clock = expect_context::<Clock>();
    let (preview, set_preview) = signal(Preview::Loading);
    // Cache a few alternatives so the next departure takes over between refreshes.
    spawn_local_scoped_with_cancellation(async move {
        loop {
            let response = fetch_journey(
                kyss_shared::JourneyOrigin::Stop(from.clone()),
                &to,
                None,
                minimum,
                bus_only,
                JourneyScope::Favourite,
            )
            .await;
            set_preview.set(match response {
                Ok(r) => Preview::Ready(
                    r.trip_patterns
                        .iter()
                        .filter_map(Departure::from_trip)
                        .collect(),
                ),
                Err(_) => Preview::Unavailable,
            });
            TimeoutFuture::new(60_000).await;
            while document().hidden() {
                TimeoutFuture::new(5000).await;
            }
        }
    });

    let summary = Memo::new(move |_| {
        preview.with(|state| {
            let now = clock.0.get();
            match state {
                Preview::Loading => (msg::loading().to_owned(), String::new(), None, None),
                Preview::Unavailable => (msg::retry().to_owned(), String::new(), None, None),
                Preview::Ready(trips) => trips
                    .iter()
                    .find_map(|trip| {
                        let left = trip.relative(now)?;
                        let change = match trip.connection {
                            Connection::Direct => None,
                            c => Some(c.label()),
                        };
                        let cancelled = trip.note == Some(DepartureNote::Cancelled);
                        Some((
                            trip.time.format("%H:%M").to_string(),
                            if cancelled { String::new() } else { left },
                            change,
                            trip.note.clone(),
                        ))
                    })
                    .unwrap_or_else(|| (msg::no_matches().into(), String::new(), None, None)),
            }
        })
    });
    view! {
        <span class="next-departure">
            {move || {
                let (time, left, change,note) = summary.get();
                view! {
                    <strong class:empty-time=left.is_empty()>{time}</strong>
                    {(!left.is_empty()).then(||view!{<span>{left}</span>})}
                    {note.map(|n|view!{<small class:warning=n!=DepartureNote::Timetable>{n.label()}</small>})}
                    {change.map(|s|view! { <small>{s}</small> })}
                }
            }}
        </span>
    }
}

fn link(trip: &TripType) -> String {
    use urlencoding::encode;
    let Some(from) = trip.from_stop.stop().filter(|s| {
        !kyss_shared::places::is_place(&s.id) && !kyss_shared::places::is_place(&trip.to_stop.id)
    }) else {
        return format!("/search?trip_type_id={}", encode(&trip.id));
    };
    format!(
        "/search?from={}&to={}&from_name={}&to_name={}&trip_type_id={}",
        encode(&from.id),
        encode(&trip.to_stop.id),
        encode(&from.name),
        encode(&trip.to_stop.name),
        encode(&trip.id)
    )
}

// Resolve visible neighbours back to their original slots, keeping the
// user's other areas untouched even when the saved list is interleaved.
fn slots(trips: &[TripType], area: Area, id: &str) -> (Option<usize>, Vec<usize>) {
    let indices = trips
        .iter()
        .enumerate()
        .filter_map(|(i, t)| area.contains(t).then_some(i))
        .collect::<Vec<_>>();
    let index = indices.iter().position(|&i| trips[i].id == id);
    (index, indices)
}

#[component]
pub fn TripTypeCard(trip_type: TripType, editing: RwSignal<bool>) -> impl IntoView {
    let app = expect_context::<AppDataSignal>();
    let href = link(&trip_type);
    let from = trip_type.from_stop;
    let to = trip_type.to_stop;
    let origin = from
        .stop()
        .map_or_else(|| msg::here().to_owned(), |s| msg::stop_name(&s.name));
    let dest = msg::stop_name(&to.name);
    let short = |name: &str| name.split(',').next().unwrap_or_default().to_owned();
    let bus_only = trip_type.bus_only;
    let area = Area::of(&to.id);
    let mode = if bus_only { msg::bus_prefix() } else { "" };
    let route = format!("{mode}{} → {}", short(&origin), short(&dest));
    let id = trip_type.id;
    let open_id = id.clone();
    let name = trip_type.name;
    let icon = trip_type.icon;
    let minimum = app.data.with_untracked(|d| d.min_transfer_minutes);
    let index = Memo::new(move |_| app.data.with(|d| slots(&d.trip_types, area, &id)));
    let shift = move |step| {
        let (Some(i), indices) = index.get_untracked() else {
            return;
        };
        if let Some(j) = i.checked_add_signed(step).filter(|&j| j < indices.len()) {
            app.data
                .update(|d| d.trip_types.swap(indices[i], indices[j]));
        }
    };
    let confirm = RwSignal::new(false);
    let remove = move |_| {
        if let (Some(i), indices) = index.get_untracked() {
            if indices.len() == 1 {
                editing.set(false);
            }
            app.data.update(|d| {
                d.trip_types.remove(indices[i]);
            });
        }
    };
    let title = format!("{} → {}", origin, dest);
    let up = msg::move_up(&name);
    let down = msg::move_down(&name);
    let delete = msg::remove_favourite(&name);
    let edit = move || editing.get();

    let label = view! {
        <FavouriteIcon name=icon />
        <span class="fav-label">
            <strong>{name}</strong>
            <span>{route}</span>
        </span>
    };
    let card = match from {
        FavouriteOrigin::Stop(stop) => view! {
            <a class="fav-tap" href=move || (!edit()).then(||href.clone()) title=title>
                {label}
                <NextDeparture from=stop.id to=to.id minimum=minimum bus_only=bus_only />
            </a>
        }
        .into_any(),
        FavouriteOrigin::Here => {
            // No periodic preview: location is requested only by this tap.
            let navigate = use_navigate();
            view! {
                <button type="button" class="fav-tap here-favourite" disabled=edit title=title
                    on:click=move |_| {
                        app.open_here(open_id.clone());
                        navigate(&href,Default::default());
                    }>
                    {label}
                    <span class="next-departure"><Icon name="locate" />{msg::open_trip()}</span>
                </button>
            }
            .into_any()
        }
    };
    view! {
        <div class="fav-card" class:editing=edit>
            {card}
            <Show when=edit>
                <div class="edit-controls">
                    <Show when=move || confirm.get() fallback={
                        let (up,down,delete)=(up.clone(),down.clone(),delete.clone());
                        move || view! {
                            <button disabled=move || index.with(|(i,_)| *i == Some(0)) aria-label=up.clone()
                                on:click=move |_| shift(-1)><Icon name="up" /></button>
                            <button disabled=move || index.with(|(i,slots)| i.is_none_or(|i|i+1>=slots.len())) aria-label=down.clone()
                                on:click=move |_| shift(1)><Icon name="down" /></button>
                            <button aria-label=delete.clone() on:click=move |_| confirm.set(true)><Icon name="remove" /></button>
                        }
                    }>
                        <button class="danger" on:click=remove>{msg::remove()}</button>
                        <button on:click=move |_| confirm.set(false)>{msg::cancel()}</button>
                    </Show>
                </div>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_uses_only_destinations_in_the_active_area() {
        let trip = |id: &str, to: &str| {
            let to_stop = kyss_shared::Stop {
                id: to.into(),
                name: to.into(),
                lat: 0.,
                lon: 0.,
                category: None,
                quay_id: None,
            };
            TripType {
                id: id.into(),
                name: id.into(),
                icon: String::new(),
                from_stop: FavouriteOrigin::Here,
                to_stop,
                line_preferences: vec![],
                bus_only: false,
            }
        };
        let mut trips = vec![
            trip("uk1", "TFL:Address:example"),
            trip("no1", "NSR:StopPlace:1"),
            trip("uk2", "TFL:Stop:example"),
            trip("no2", "NSR:StopPlace:2"),
        ];
        trips[2].from_stop = FavouriteOrigin::Stop(trips[0].to_stop.clone());
        assert_eq!(link(&trips[2]), "/search?trip_type_id=uk2");
        let (pos, indices) = slots(&trips, Area::London, "uk2");
        assert_eq!(pos, Some(1));
        assert_eq!(indices, [0, 2]);
        trips.swap(indices[0], indices[1]);
        assert_eq!(slots(&trips, Area::London, "uk2").0, Some(0));
        assert_eq!(slots(&trips, Area::Norway, "no2"), (Some(1), vec![1, 3]));
        assert_eq!(slots(&trips, Area::London, "no1").0, None);
    }
}
