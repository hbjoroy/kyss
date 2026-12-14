use crate::app::Clock;
use crate::components::icon::Icon;
use crate::components::route_detail::RouteDetailView;
use crate::components::trip_detail_view::FullTripViewSignal;
use crate::journey::{
    Connection, Departure, Segment, duration, format_time, is_delayed, segments, transfer_summary,
};
use kyss_shared::{JourneyResult, Leg, TransportMode, TripPattern};
use leptos::prelude::*;

#[component]
pub fn JourneyResults(result: JourneyResult) -> impl IntoView {
    if result.trip_patterns.is_empty() {
        return view! { <p class="no-results">"Ingen reiser funne. Prøv ei anna tid."</p> }
            .into_any();
    }

    view! {
        <div class="journey-results">
            {result.trip_patterns.into_iter().map(|pattern| view! {
                <TripPatternCard pattern=pattern />
            }).collect_view()}
        </div>
    }
    .into_any()
}

fn line_label(leg: &Leg) -> String {
    match &leg.line {
        Some(line) => format!("{}\u{a0}{}", leg.mode, line.public_code),
        None => leg.mode.to_string(),
    }
}

#[component]
fn TripPatternCard(pattern: TripPattern) -> impl IntoView {
    let clock = expect_context::<Clock>();
    let expanded = RwSignal::new(false);
    let full_trip = expect_context::<FullTripViewSignal>();
    let start = format_time(&pattern.start_time);
    let end = format_time(&pattern.end_time);
    let duration = duration(pattern.duration);
    let connection = Connection::between(&pattern.legs);
    let departure = Departure::from_trip(&pattern);
    let left = Memo::new(move |_| {
        departure
            .as_ref()
            .map(|d| d.relative(clock.0.get()).unwrap_or_else(|| "Gått".into()))
    });
    let delay = pattern.legs.first().and_then(|leg| {
        let aimed = leg.aimed_start.as_deref()?;
        is_delayed(Some(aimed), &leg.expected_start)
            .then(|| format!("Planlagt {}", format_time(aimed)))
    });
    let next_day = pattern.end_time.get(..10) != pattern.start_time.get(..10);
    let track = segments(&pattern)
        .into_iter()
        .map(|segment| {
            let (class, length) = match segment {
                Segment::Ride(ms) => ("ride", ms),
                Segment::Gap(ms) => ("gap", ms),
            };
            view! { <span class=class style:flex-grow=length.to_string()></span> }
        })
        .collect_view();
    let lines = pattern
        .legs
        .iter()
        .filter(|l| l.mode != TransportMode::Foot || !matches!(connection, Connection::Changes(_)))
        .map(line_label)
        .collect::<Vec<_>>()
        .join(" → ");
    let description = match connection {
        Connection::Changes(_) => transfer_summary(&pattern.legs),
        Connection::Direct => pattern
            .legs
            .iter()
            .find(|l| l.mode != TransportMode::Foot)
            .and_then(|l| l.destination.as_deref())
            .map(|s| format!("Mot {s}"))
            .unwrap_or_default(),
        Connection::Walk => "Gange".into(),
    };
    let pattern = StoredValue::new(pattern);
    view! {
        <article class="trip-pattern">
            <button class="trip-summary" aria-expanded=move || expanded.get().to_string()
                on:click=move |_| expanded.update(|open| *open = !*open)>
                <span class="trip-overview">
                    <strong class:delayed=delay.is_some()>{start}</strong>
                    <span class="connection">{connection.label()}</span>
                    <strong>{end}{next_day.then(||view!{ <sup>"+1"</sup> })}</strong>
                </span>
                <span aria-hidden="true" class="journey-track">{track}</span>
                <span class="trip-notes">
                    <span>{left}</span>
                    <span>{duration}</span>
                    <span class="lines">{lines}</span>
                </span>
                <span class="trip-subtitle">
                    {delay.map(|d| view! {<span class="delayed">{d}</span>})}
                    <span>{description}</span>
                    <Icon name="chevron" />
                </span>
            </button>
            {move || expanded.get().then(|| view! {
                <div class="trip-detail-section">
                    <div class="route-tools">
                        <button class="text-button" on:click=move |_| full_trip.0.set(Some(pattern.get_value()))>
                            "Vis heile reisa"
                        </button>
                        <span>"Trykk på eit stopp"</span>
                    </div>
                    <RouteDetailView pattern=pattern.get_value() />
                </div>
            })}
        </article>
    }
}
