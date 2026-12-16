use crate::app::Clock;
use crate::components::icon::Icon;
use crate::components::route_detail::RouteDetailView;
use crate::components::traffic::{Board, BoardHighlights, observe, road_reports, same_run};
use crate::components::transit::{Navigation, Page};
use crate::components::trip_detail_view::FullTripViewSignal;
use crate::journey::{
    Connection, Departure, Segment, duration, format_time, is_delayed, segments, timestamp,
    transfer_summary,
};
use kyss_shared::{JourneyResult, Leg, TransportMode, TripPattern};
use leptos::prelude::*;

#[component]
pub fn JourneyResults(result: JourneyResult, stops: Option<(String, String)>) -> impl IntoView {
    let (board, expired) = observe(stops);
    let empty = result.trip_patterns.is_empty();
    let roads = road_reports(&result.trip_patterns);
    view! {
        <Show when=move || expired.get()>
            <p class="bulletin">"Søket er over ein time gammalt. Trykk på «Oppdater» for å hente nye avgangar."</p>
        </Show>
        <BoardHighlights board=board trips=result.trip_patterns.clone() />
        {roads}
        {empty.then(||view!{<p class="no-results">"Ingen reiser funne. Prøv ei anna tid."</p>})}
        <div class="journey-results">
            {result.trip_patterns.into_iter().map(|pattern| view! {
                <TripPatternCard pattern=pattern board=board />
            }).collect_view()}
        </div>
    }
}

#[derive(PartialEq, Eq)]
struct TripTimes {
    start: String,
    end: String,
    duration: String,
    delay: Option<String>,
    schedule: bool,
}

fn line_label(leg: &Leg) -> String {
    match &leg.line {
        Some(line) => format!("{}\u{a0}{}", leg.mode, line.public_code),
        None => leg.mode.to_string(),
    }
}

#[component]
fn TripPatternCard(pattern: TripPattern, board: Board) -> impl IntoView {
    let clock = expect_context::<Clock>();
    let expanded = RwSignal::new(false);
    let full_trip = expect_context::<FullTripViewSignal>();
    let connection = Connection::between(&pattern.legs);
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
    let nav = expect_context::<Navigation>();
    let lines = pattern
        .legs
        .iter()
        .filter(|l| l.mode != TransportMode::Foot || !matches!(connection, Connection::Changes(_)))
        .enumerate().map(|(i,leg)|{
            let label=line_label(leg);
            let link=if let Some(page)=Page::line(leg){
                let title=format!("Vis linje {}",leg.line.as_ref().unwrap().public_code);
                view!{<button class="line-link" aria-label=title on:click=move |_|nav.open(page.clone())>{label}</button>}.into_any()
            }else{view!{<span>{label}</span>}.into_any()};
            view!{ { (i>0).then_some(" → ") } {link} }
        }).collect_view();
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
    let live = Memo::new(move |_| {
        pattern.with_value(|p| {
            let leg = p.legs.first()?;
            (p.legs.len() == 1)
                .then(|| board.with(|calls| calls.iter().find(|c| same_run(c, leg)).cloned()))
                .flatten()
        })
    });
    let is_cancelled = Memo::new(move |_| {
        pattern.with_value(|p| p.legs.iter().any(|l| l.cancelled))
            || live.with(|c| c.as_ref().is_some_and(|c| c.cancelled))
    });
    // Keep an expanded map mounted while only the prediction changes.
    let cancelled = move || is_cancelled.get();
    let times = Memo::new(move |_| {
        pattern.with_value(|p| {
            let c = live.get().filter(|c| c.realtime && !c.cancelled);
            let first = p.legs.first();
            let start = c.as_ref().map_or(&p.start_time, |c| &c.expected);
            let end = c
                .as_ref()
                .and_then(|c| c.arrival.as_ref())
                .unwrap_or(&p.end_time);
            let aimed = first.and_then(|l| l.aimed_start.as_deref());
            let delay = aimed
                .filter(|a| is_delayed(Some(a), start))
                .map(|a| format!("Planlagt {}", format_time(a)));
            let schedule = !cancelled()
                && c.is_none()
                && first
                    .and_then(|l| l.boarding.as_ref())
                    .is_some_and(|b| !b.realtime);
            let length = timestamp(start)
                .zip(timestamp(end))
                .map_or(p.duration, |(a, b)| (b - a) / 1000);
            TripTimes {
                start: start.clone(),
                end: end.clone(),
                duration: duration(length),
                delay,
                schedule,
            }
        })
    });
    let left = Memo::new(move |_| {
        if cancelled() {
            return "Innstilt".to_owned();
        }
        let now = clock.0.get();
        times
            .with(|t| {
                chrono::DateTime::parse_from_rfc3339(&t.start)
                    .ok()
                    .and_then(|time| {
                        Departure {
                            time,
                            connection,
                            note: None,
                        }
                        .relative(now)
                    })
            })
            // A past prediction alone does not confirm an actual departure.
            .unwrap_or_else(|| "Tid passert".into())
    });
    let notices = Memo::new(move |_| {
        let mut list = pattern.with_value(|p| {
            p.legs
                .iter()
                .flat_map(|leg| leg.notices.clone())
                .collect::<Vec<_>>()
        });
        if let Some(call) = live.get() {
            for n in call.notices {
                if !list.contains(&n) {
                    list.push(n)
                }
            }
        }
        list
    });
    view! {
        <article class="trip-pattern" class:is-cancelled=cancelled>
            <div class="trip-summary">
                <button class="summary-action" aria-expanded=move || (expanded.get() && !cancelled()).to_string()
                disabled=cancelled on:click=move |_| expanded.update(|open| *open = !*open)>
                <span class="trip-overview">
                    <strong class:delayed=move || times.with(|t|t.delay.is_some())>{move ||times.with(|t|format_time(&t.start))}</strong>
                    <span class="connection">{connection.label()}</span>
                    <strong>{move ||times.with(|t|format_time(&t.end))}{move || times.with(|t|t.end.get(..10)!=t.start.get(..10)).then(||view!{ <sup>"+1"</sup> })}</strong>
                </span>
                </button>
                <span aria-hidden="true" class="journey-track">{track}</span>
                <span class="trip-notes">
                    <span>{left}</span>
                    <span>{move ||times.with(|t|t.duration.clone())}</span>
                    <span class="lines">{lines}</span>
                </span>
                <span class="trip-subtitle">
                    {move ||times.with(|t|t.delay.clone()).map(|d|view!{<span class="delayed">{d}</span>})}
                    {move ||times.with(|t|t.schedule).then(||view!{<span class="timetable">"Rutetid"</span>})}
                    <span>{description}</span>
                    <Icon name="chevron" />
                </span>
            </div>
            {move ||notices.get().into_iter().map(|notice|view!{
                <div class="bulletin" class:cancelled=cancelled>
                    <strong>"Trafikkmelding"{notice.published.map(|t|format!(" · meldt {}",format_time(&t)))}</strong>
                    <span>{notice.text}</span>
                </div>
            }).collect_view()}
            {move || (expanded.get() && !cancelled()).then(|| view! {
                <div class="trip-detail-section">
                    <div class="route-tools">
                        <button class="text-button" on:click=move |_| full_trip.0.set(Some(pattern.get_value()))>
                            "Vis heile reisa"
                        </button>
                        <span>"Bruk to fingrar på kartet"</span>
                    </div>
                    <RouteDetailView pattern=pattern.get_value() />
                </div>
            })}
        </article>
    }
}
