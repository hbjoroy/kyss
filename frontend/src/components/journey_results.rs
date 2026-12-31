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
use kyss_shared::{JourneyResult, Leg, Notice, TransportMode, TripPattern};
use leptos::prelude::*;

fn international(trip: &TripPattern) -> bool {
    if trip.legs.iter().any(|l| {
        l.line
            .as_ref()
            .is_some_and(|s| s.id.starts_with(kyss_shared::athens::LINE))
    }) {
        return true;
    }
    trip.legs.iter().any(|l| {
        l.from_id
            .as_deref()
            .is_some_and(|s| s.starts_with(kyss_shared::london::STOP))
            || l.line
                .as_ref()
                .is_some_and(|l| l.id.starts_with(kyss_shared::london::LINE))
    })
}

// TfL often repeats the same line status on every alternative. Keep the
// original notices on each leg for the full journey.
fn common_notices(trips: &[TripPattern]) -> Vec<Notice> {
    let mut shared = Vec::new();
    if let Some((first, rest)) = trips.split_first().filter(|(trip, _)| international(trip)) {
        for notice in first.legs.iter().flat_map(|l| &l.notices) {
            if !shared.contains(notice)
                && rest
                    .iter()
                    .all(|t| t.legs.iter().any(|l| l.notices.contains(notice)))
            {
                shared.push(notice.clone());
            }
        }
    }
    shared
}

fn bulletin(notice: Notice, cancelled: impl Fn() -> bool + Send + Sync + 'static) -> impl IntoView {
    let title = format!(
        "Trafikkmelding{}",
        notice
            .published
            .map(|t| format!(" · meldt {}", format_time(&t)))
            .unwrap_or_default()
    );
    view! {
        <div class="bulletin" class:cancelled=cancelled>
            <strong>{title}</strong>
            <span>{notice.text}</span>
        </div>
    }
}

#[component]
pub fn JourneyResults(result: JourneyResult, stops: Option<(String, String)>) -> impl IntoView {
    let (board, expired) = observe(stops);
    let shared = StoredValue::new(common_notices(&result.trip_patterns));
    let empty = result.trip_patterns.is_empty();
    let tradeoff = result.fewer_changes().map(|(changes, extra)| {
        let delay = if extra < 60 {
            "under 1 min".to_owned()
        } else {
            duration(extra)
        };
        let saved = if changes == 1 {
            "eitt byte færre".to_owned()
        } else {
            format!("{changes} færre byte")
        };
        format!("Tilrådd · {saved} · fram {delay} seinare")
    });
    let roads = road_reports(&result.trip_patterns);
    view! {
        <Show when=move || expired.get()>
            <p class="bulletin">"Søket er over ein time gammalt. Trykk på «Oppdater» for å hente nye avgangar."</p>
        </Show>
        <BoardHighlights board=board trips=result.trip_patterns.clone() />
        {roads}
        {shared.get_value().into_iter().map(|n|bulletin(n,||false)).collect_view()}
        {empty.then(||view!{<p class="no-results">"Ingen reiser funne. Prøv ei anna tid."</p>})}
        <div class="journey-results">
            {result.trip_patterns.into_iter().enumerate().map(|(i,pattern)| view! {
                <TripPatternCard pattern=pattern board=board shared=shared tradeoff=tradeoff.clone().filter(|_| i==0) />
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
fn TripPatternCard(
    pattern: TripPattern,
    board: Board,
    shared: StoredValue<Vec<Notice>>,
    tradeoff: Option<String>,
) -> impl IntoView {
    let clock = expect_context::<Clock>();
    let expanded = RwSignal::new(false);
    let full_trip = expect_context::<FullTripViewSignal>();
    let international_trip = international(&pattern);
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
    let approach = pattern
        .legs
        .first()
        .filter(|l| l.mode == TransportMode::Foot)
        .and_then(|walk| timestamp(&walk.expected_start).zip(timestamp(&walk.expected_end)))
        .map(|(start, end)| duration(((end - start) / 1000).max(60)));
    let boarding = pattern
        .legs
        .iter()
        .find(|l| l.mode != TransportMode::Foot)
        .filter(|l| (international_trip && l.mode == TransportMode::Bus) || approach.is_some())
        .and_then(|leg| {
            let page = Page::Stop(leg.from_id.clone()?);
            let at = leg.from_name.clone();
            let departure = format!(
                "{} kl. {}",
                line_label(leg),
                format_time(&leg.expected_start)
            );
            let alight = leg.to_name.split(" · ").next()?.to_owned();
            let walk = pattern
                .legs
                .last()
                .filter(|l| l.mode == TransportMode::Foot && connection == Connection::Direct)
                .and_then(|l| timestamp(&l.expected_end).zip(timestamp(&l.expected_start)))
                .map(|(end, start)| {
                    format!(
                        " · gå\u{a0}{}",
                        duration((end - start) / 1000).replace(' ', "\u{a0}")
                    )
                })
                .unwrap_or_default();
            Some(view! {
                <div class="bus-boarding">
                    {approach.as_ref().map(|time|format!("Gå {time} til "))}
                    <button class="stop-link" on:click=move |_|nav.open(page.clone())>{at}</button>
                    {approach.map(|_|view!{<br/><strong>{departure}</strong>})}
                    <span>{format!(" → {alight}{walk}")}</span>
                </div>
            })
        });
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
            let mut items = Vec::new();
            for n in p.legs.iter().flat_map(|leg| &leg.notices) {
                if !items.contains(n) && !shared.with_value(|common| common.contains(n)) {
                    items.push(n.clone());
                }
            }
            items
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
    let outdated = move || {
        cancelled()
            || times.with(|t| {
                timestamp(&t.start).is_none_or(|start| start < clock.0.get())
                    || pattern.with_value(|p| p.end_time != t.end)
            })
    };
    view! {
        <article class="trip-pattern" class:is-cancelled=cancelled>
            {tradeoff.map(|text|view!{<p class="trip-tradeoff" hidden=outdated>{text}</p>})}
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
                    <span class="lines" class:london-lines=international_trip>{lines}</span>
                </span>
                <span class="trip-subtitle">
                    {move ||times.with(|t|t.delay.clone()).map(|d|view!{<span class="delayed">{d}</span>})}
                    {move ||times.with(|t|t.schedule).then(||view!{<span class="timetable">"Rutetid"</span>})}
                    <span>{description}</span>
                    <Icon name="chevron" />
                </span>
            </div>
            {boarding}
            {move ||notices.get().into_iter().map(|n|bulletin(n,cancelled)).collect_view()}
            {move || (expanded.get() && !cancelled()).then(|| view! {
                <div class="trip-detail-section">
                    <div class="route-tools">
                        <button class="text-button" on:click=move |_| full_trip.0.set(Some(pattern.get_value()))>
                            "Vis heile reisa"
                        </button>
                        <span>"Bruk to fingrar på kartet"</span>
                    </div>
                    <RouteDetailView pattern={
                        let mut detail = pattern.get_value();
                        if international_trip {
                            for l in &mut detail.legs { l.notices.clear(); }
                        }
                        detail
                    } />
                </div>
            })}
        </article>
    }
}
