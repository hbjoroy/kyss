use crate::app::Clock;
use crate::components::route_map::{
    MapState, boarding_stop, map_data, map_enabled, services, stop_ids,
};
use crate::components::trip_detail_view::FullTripViewSignal;
use crate::components::{
    icon::Icon,
    transit::{Navigation, Page, SelectedVisit},
};
use crate::i18n as msg;
use crate::journey::{format_time, is_delayed, timestamp};
use kyss_shared::{Leg, ServiceJourneyRealtime, TransportMode, TripPattern};
use leptos::prelude::*;
use leptos::task::spawn_local_scoped_with_cancellation;
use wasm_bindgen::JsCast;

#[component]
pub fn RouteDetailView(pattern: TripPattern, #[prop(optional)] fullscreen: bool) -> impl IntoView {
    let now_signal = expect_context::<Clock>().0;
    let geometry = map_data(&pattern.legs);
    let full_trip = expect_context::<FullTripViewSignal>();
    let run = use_context::<SelectedVisit>().is_some();
    let nav = expect_context::<Navigation>();
    let paused =
        move || !run && (nav.active() || (!fullscreen && full_trip.0.with(Option::is_some)));
    let map = MapState {
        ready: RwSignal::new(false),
        selected: RwSignal::new(None),
    };
    provide_context(map);
    // Keep the usual sheet preference when returning from the walking map.
    let folded = RwSignal::new(false);
    let walking = RwSignal::new(false);
    let walking_folded = RwSignal::new(true);
    let sheet = move || {
        if walking.get() {
            walking_folded
        } else {
            folded
        }
    };
    let legs_signal = RwSignal::new(pattern.legs);

    let sj_ids: Vec<_> = legs_signal.with_untracked(|legs| {
        legs.iter()
            .enumerate()
            .filter_map(|(i, leg)| {
                leg.service_journey_id
                    .clone()
                    .filter(|id| !id.starts_with(kyss_shared::athens::RUN))
                    .map(|id| (i, id))
            })
            .collect()
    });
    if !sj_ids.is_empty() {
        spawn_local_scoped_with_cancellation(async move {
            loop {
                if !document().hidden()
                    && (run
                        || (!nav.active_untracked()
                            && (fullscreen || full_trip.0.with_untracked(Option::is_none))))
                {
                    for (i, id) in &sj_ids {
                        let (date, boarding) = legs_signal.with_untracked(|legs| {
                            let leg = &legs[*i];
                            let index = map_enabled()
                                .then(|| approach_index(leg, js_sys::Date::now() as i64))
                                .flatten();
                            (leg.service_date.clone(), index)
                        });
                        if let Ok(rt) = fetch_service_journey_realtime(id, date, boarding).await {
                            legs_signal.update(|legs| update_leg_from_realtime(&mut legs[*i], &rt));
                        }
                    }
                }
                gloo_timers::future::TimeoutFuture::new(30_000).await;
            }
        });
    }

    view! {
        <div class="route-detail">
            <div class="route-sheet" class:folded=move || sheet().get()>
                {fullscreen.then(|| view!{
                    <button class="sheet-toggle" aria-expanded=move || (!sheet().get()).to_string()
                        on:click=move |_| sheet().update(|v| *v = !*v)>
                        <crate::components::icon::Icon name="chevron" />
                        {move || if sheet().get() { msg::show_plan() } else { msg::hide_plan() }}
                    </button>
                })}
                <div class="route-legs">
                {move || legs_signal.get().into_iter()
                    .map(|leg| view! { <LegTimeline leg=leg now=now_signal /> })
                    .collect_view()}
                </div>
            </div>
            {move || {
                if paused() {
                    walking.set(false);
                    map.ready.set(false);
                    map.selected.set(None);
                    return None;
                }
                geometry.as_ref().map(|data| view! {
                    <kyss-route-map data-route=data.clone() data-stop-ids=legs_signal.with_untracked(|legs|stop_ids(legs))
                        data-boarding=legs_signal.with_untracked(|legs| if run {None} else {boarding_stop(legs)})
                        data-services=move || legs_signal.with(|legs| services(legs)) role="region" aria-label=msg::route_map()
                        on:change=move |ev| {
                            let target = event_target::<web_sys::Element>(&ev);
                            if nav.map_target(&target) { return; }
                            let ready = target.has_attribute("data-ready");
                            if map.ready.get_untracked() != ready { map.ready.set(ready); }
                            let locating = ready && target.has_attribute("data-locating");
                            if locating != walking.get_untracked() {
                                walking_folded.set(true);
                                walking.set(locating);
                            }
                            map.selected.set(target.get_attribute("data-selected"));
                        }>
                    </kyss-route-map>
                })
            }}
        </div>
    }
}

// The real-time request runs every 30 seconds. Allow one minute of lead
// time so a map held open can show the approach at the ten-minute mark.
fn approach_index(leg: &Leg, now: i64) -> Option<usize> {
    let boarding = leg.boarding.as_ref()?;
    (boarding.index > 0
        && boarding.approach.is_none()
        && leg.polyline.is_some()
        && matches!(leg.mode, TransportMode::Bus | TransportMode::Coach)
        && (1..=11 * 60_000).contains(&(boarding_time(leg)? - now)))
    .then_some(boarding.index)
}

fn boarding_time(leg: &Leg) -> Option<i64> {
    let arrival = leg
        .boarding
        .as_ref()
        .and_then(|b| b.expected_arrival.as_deref())
        .and_then(timestamp);
    arrival.or_else(|| timestamp(&leg.expected_start))
}

fn arrival_label(info: Option<(i64, &'static str)>, now: i64) -> Option<String> {
    let (eta, label) = info?;
    let left = eta - now;
    if !(1..=10 * 60_000).contains(&left) {
        return None;
    }
    Some(if left < 60_000 {
        msg::soon(label)
    } else {
        msg::eta(label, left / 60_000)
    })
}

/// The same stop can occur more than once on a run.
fn update_leg_from_realtime(leg: &mut Leg, rt: &ServiceJourneyRealtime) {
    for call in &rt.estimated_calls {
        let is_boarding = match (&leg.boarding, call.index) {
            (Some(b), Some(i)) => i == b.index,
            _ => call.name == leg.from_name,
        };
        if is_boarding {
            leg.cancelled |= call.cancelled;
            if let Some(ref t) = call.expected_departure {
                leg.expected_start = t.clone();
            }
            if let Some(b) = &mut leg.boarding {
                b.expected_arrival = call.expected_arrival.clone();
                b.realtime = call.realtime.unwrap_or(false);
                if let Some(path) = &rt.approach {
                    b.approach = Some(path.clone());
                }
            }
        }
        if call.name == leg.to_name
            && let Some(ref t) = call.expected_arrival
        {
            leg.expected_end = t.clone();
        }
    }

    // Update intermediate stops
    for notice in &rt.notices {
        if !leg.notices.contains(notice) {
            leg.notices.push(notice.clone());
        }
    }
    for stop in &mut leg.intermediate_stops {
        if let Some(call) = rt.estimated_calls.iter().find(|c| {
            if let Some(index) = stop.index {
                c.index == Some(index)
            } else {
                c.name == stop.name
            }
        }) {
            stop.cancelled = call.cancelled;
            stop.expected_arrival = call.expected_arrival.clone();
            stop.expected_departure = call.expected_departure.clone();
        }
    }
}

async fn fetch_service_journey_realtime(
    sj_id: &str,
    date: Option<String>,
    boarding: Option<usize>,
) -> Result<ServiceJourneyRealtime, String> {
    let window = web_sys::window().unwrap();
    let mut url = format!("/api/service-journey/{}", urlencoding::encode(sj_id));
    if let Some(date) = date {
        url.push_str(&format!("?date={}", urlencoding::encode(&date)));
        if let Some(index) = boarding {
            url.push_str(&format!("&boarding={index}"));
        }
    }

    let request = web_sys::Request::new_with_str(&url).map_err(|e| format!("{:?}", e))?;

    let resp = wasm_bindgen_futures::JsFuture::from(window.fetch_with_request(&request))
        .await
        .map_err(|e| format!("{:?}", e))?;
    let resp: web_sys::Response = resp.dyn_into().map_err(|e| format!("{:?}", e))?;

    if !resp.ok() {
        return Err("Service journey fetch failed".to_string());
    }

    let json = wasm_bindgen_futures::JsFuture::from(resp.json().unwrap())
        .await
        .map_err(|e| format!("{:?}", e))?;
    serde_wasm_bindgen::from_value(json).map_err(|e| format!("{:?}", e))
}

#[component]
fn LegTimeline(leg: Leg, now: ReadSignal<i64>) -> impl IntoView {
    let is_walking = leg.mode == TransportMode::Foot;

    if is_walking {
        let to_name = msg::stop_name(&leg.to_name);
        let start_time = format_time(&leg.expected_start);
        let end_time = format_time(&leg.expected_end);
        return view! {
            <div class="timeline-walk">
                <div class="timeline-walk-icon">"🚶"</div>
                <div class="timeline-walk-info">
                    <span class="timeline-walk-label">{msg::walk_to()}{to_name}</span>
                    <span class="timeline-walk-time">{start_time}" → "{end_time}</span>
                </div>
            </div>
        }
        .into_any();
    }

    let line_label = leg
        .line
        .as_ref()
        .map(|l| {
            format!(
                "{} {}",
                l.public_code,
                leg.destination.as_deref().unwrap_or(&l.name)
            )
        })
        .unwrap_or_else(|| leg.mode.to_string());

    let nav = expect_context::<Navigation>();
    let current = use_context::<SelectedVisit>();
    let selected = current.and_then(|v| v.0);
    let first = leg.boarding.as_ref().map(|b| b.index);
    let last = first.map(|start| start + leg.intermediate_stops.len() + 1);
    let header = if current.is_some() {
        view! { <strong class="timeline-line-label">{msg::stops()}</strong> }.into_any()
    } else if let Some(page) = Page::line(&leg) {
        let line = leg.line.as_ref().unwrap();
        let code = line.public_code.clone();
        let title = msg::view_line(&code);
        let head = leg.destination.clone().unwrap_or_else(|| line.name.clone());
        let action = if let Some(run) = Page::run(&leg) {
            view!{<button class="timeline-line-label run-link" on:click=move |_|nav.open(run.clone())>
                {head}<Icon name="chevron"/>
            </button>}.into_any()
        } else {
            view! {<span class="timeline-line-label">{msg::towards(head)}</span>}.into_any()
        };
        view!{
            <button class="line-chip" aria-label=title on:click=move |_|nav.open(page.clone())>{code}</button>
            {action}
        }.into_any()
    } else {
        view!{<span class="timeline-mode-icon">{leg.mode.to_string()}</span><span class="timeline-line-label">{line_label}</span>}.into_any()
    };

    let from_name = msg::stop_name(&leg.from_name);
    let to_name = msg::stop_name(&leg.to_name);
    let dep_time = leg.expected_start.clone();
    let arr_time = leg.expected_end.clone();
    let aimed_dep = leg.aimed_start.clone();
    let aimed_arr = leg.aimed_end.clone();
    let eta = if leg.service_journey_id.is_some()
        && !leg.cancelled
        && matches!(leg.mode, TransportMode::Bus | TransportMode::Coach)
    {
        let label = match leg.boarding.as_ref() {
            Some(b) if b.expected_arrival.is_some() && b.realtime => msg::arriving(),
            Some(b) if b.expected_arrival.is_some() => msg::as_scheduled(),
            _ => msg::departure(),
        };
        boarding_time(&leg).map(|time| (time, label))
    } else {
        None
    };
    let intermediate = leg.intermediate_stops;
    let arriving = Memo::new(move |_| arrival_label(eta, now.get()));
    let stop_count = intermediate.len() + 2;

    view! {
        <div class="timeline-leg">
            <div class="timeline-leg-header">
                {header}
                <span class="timeline-stop-count">{msg::stop_count(stop_count)}</span>
            </div>
            {leg.cancelled.then(||view!{<strong class="delayed">{msg::cancelled()}</strong>})}
            {leg.notices.into_iter().map(|n|view!{<div class="bulletin">{msg::notice(n.text)}</div>}).collect_view()}
            {move || arriving.get().map(|label| view! { <div class="boarding-eta">{label}</div> })}
            <div class="timeline-stops">
                {
                    let dep = dep_time.clone();
                    let aimed = aimed_dep.clone();
                    let name = from_name.clone();
                    view! {
                        <TimelineStop
                            name=name
                            time=dep.clone()
                            aimed_time=aimed
                            stop_id=leg.from_id.clone()
                            highlight=selected.zip(first).is_some_and(|(a,b)|a==b)
                            position=Some([leg.from_lon, leg.from_lat])
                            is_origin=true
                            is_destination=false
                            now=now
                        />
                    }
                }

                {intermediate
                    .into_iter()
                    .map(|stop| {
                        let time = stop
                            .expected_arrival
                            .clone()
                            .or(stop.aimed_arrival.clone())
                            .unwrap_or_default();
                        let aimed = stop.aimed_arrival.clone();
                        let name = stop.name.clone();
                        view! {
                            <TimelineStop
                                name=name
                                time=time
                                aimed_time=aimed
                                stop_id=stop.stop_id
                                highlight=selected.zip(stop.index).is_some_and(|(a,b)|a==b)
                                cancelled=stop.cancelled
                                position=stop.position
                                is_origin=false
                                is_destination=false
                                now=now
                            />
                        }
                    })
                    .collect_view()}

                {
                    let arr = arr_time.clone();
                    let aimed = aimed_arr.clone();
                    let name = to_name.clone();
                    view! {
                        <TimelineStop
                            name=name
                            time=arr.clone()
                            aimed_time=aimed
                            is_origin=false
                            stop_id=leg.to_id.clone()
                            highlight=selected.zip(last).is_some_and(|(a,b)|a==b)
                            position=Some([leg.to_lon, leg.to_lat])
                            is_destination=true
                            now=now
                        />
                    }
                }
            </div>
        </div>
    }
    .into_any()
}

#[component]
fn TimelineStop(
    name: String,
    stop_id: Option<String>,
    highlight: bool,
    #[prop(optional)] cancelled: bool,
    position: Option<[f64; 2]>,
    time: String,
    aimed_time: Option<String>,
    is_origin: bool,
    is_destination: bool,
    now: ReadSignal<i64>,
) -> impl IntoView {
    let nav = expect_context::<Navigation>();
    let map = expect_context::<MapState>();
    let point = position.map(|[lon, lat]| format!("{lon},{lat}"));
    let label = msg::on_map(&name);
    let time_ms = timestamp(&time).unwrap_or_default();
    let time_display = if time.is_empty() {
        "·".to_owned()
    } else {
        format_time(&time)
    };

    let delayed = is_delayed(aimed_time.as_deref(), &time);
    let aimed_display = if delayed {
        aimed_time.as_ref().map(|t| format_time(t))
    } else {
        None
    };

    let passed = Memo::new(move |_| {
        if time_ms > 0 {
            now.get() > time_ms
        } else {
            false
        }
    });

    let stop_class = move || {
        let mut cls = String::from("timeline-stop");
        if is_origin {
            cls.push_str(" timeline-stop--origin");
        }
        if is_destination {
            cls.push_str(" timeline-stop--destination");
        }
        if highlight {
            cls.push_str(" chosen-visit");
        }
        if passed.get() && !highlight {
            cls.push_str(" timeline-stop--passed");
        }
        cls
    };

    view! {
        <div class=stop_class>
            <div class="timeline-dot-col">
                <div class="timeline-dot"></div>
            </div>
            <div class="timeline-stop-time" class:struck=cancelled>
                <span class:delayed=delayed>{time_display.clone()}</span>
                {aimed_display.map(|a| view! { <span class="aimed-time">" "{a}</span> })}
            </div>
            {if let Some(id)=stop_id{
                view!{<button class="timeline-stop-name stop-link" on:click=move |_|nav.open(Page::Stop(id.clone()))>
                    {name.clone()}{cancelled.then_some(msg::cancel_suffix())}</button>}.into_any()
            }else{view!{<span class="timeline-stop-name">{name.clone()}</span>}.into_any()}}
            {move || {
                if map.ready.get() && let Some(ref coords) = point {
                    let chosen = coords.clone();
                    let selected = move || map.selected.with(|v| v.as_ref() == Some(&chosen)).to_string();
                    view! {
                        <button type="button" class="focus-stop" data-point=coords.clone()
                            aria-pressed=selected aria-label=label.clone() title=label.clone()><Icon name="pin"/></button>
                    }.into_any()
                } else {
                    ().into_any()
                }
            }}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_down_to_arrival_not_departure() {
        let leg: Leg = serde_json::from_value(serde_json::json!({
            "mode":"bus","from_name":"A","to_name":"B","from_lat":60,"from_lon":5,
            "to_lat":60,"to_lon":5,"expected_start":"2026-12-14T21:37:42+01:00",
            "expected_end":"2026-12-14T21:49:00+01:00","polyline":"line",
            "boarding":{"index":25,"expected_arrival":"2026-12-14T21:37:12+01:00","realtime":true}
        }))
        .unwrap();
        let eta = boarding_time(&leg).unwrap();
        let label = Some((eta, "Kjem"));
        assert_eq!(eta, timestamp("2026-12-14T21:37:12+01:00").unwrap());
        assert_eq!(approach_index(&leg, eta - 610_000), Some(25));
        assert_eq!(arrival_label(label, eta - 600_001), None);
        assert_eq!(
            arrival_label(label, eta - 600_000).as_deref(),
            Some("Kjem om 10 min")
        );
        assert_eq!(arrival_label(label, eta), None);
    }
}
