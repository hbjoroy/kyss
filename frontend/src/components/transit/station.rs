use super::{Navigation, Page, fetch, waiting};
use crate::i18n as msg;
use crate::journey::{format_time, is_delayed, timestamp};
use gloo_timers::future::TimeoutFuture;
use kyss_shared::transit::{Station, Visit};
use leptos::{prelude::*, task::spawn_local_scoped_with_cancellation};

fn partition(visits: &[Visit], now: i64) -> (Vec<&Visit>, Vec<&Visit>) {
    let mut past = vec![];
    let mut next = vec![];
    for v in visits {
        let Some(delta) = timestamp(&v.time).map(|t| t - now) else {
            continue;
        };
        if !(-300_000..=900_000).contains(&delta) {
            continue;
        }
        if v.actual || delta < 0 {
            past.push(v)
        } else {
            next.push(v)
        }
    }
    past.reverse();
    (past, next)
}

fn visit_button(v: &Visit, previous: bool) -> impl IntoView + use<> {
    let nav = expect_context::<Navigation>();
    let page = Page::Run {
        id: v.journey.clone(),
        date: v.date.clone(),
        index: Some(v.index),
    };
    let label = if v.cancelled {
        msg::cancelled()
    } else if v.actual {
        if v.alight_only {
            msg::arrived()
        } else {
            msg::departed()
        }
    } else if previous && v.realtime {
        msg::estimate()
    } else if v.arrived && !previous {
        msg::at_stop()
    } else if v.realtime {
        msg::expected()
    } else {
        msg::scheduled()
    };
    let destination = if v.destination.trim().is_empty() || v.alight_only {
        msg::terminus().into()
    } else {
        v.destination.clone()
    };
    let mut meta = vec![label.to_owned()];
    let arrival = (!previous && !v.arrived && !v.alight_only && !v.cancelled)
        .then(|| v.expected_arrival.clone())
        .flatten()
        .filter(|t| t.get(..16) != v.time.get(..16));
    if v.time.get(..16) != v.scheduled.get(..16) && !v.cancelled {
        meta.push(msg::planned_label(format_time(&v.scheduled)))
    }
    if let Some(p) = &v.platform {
        meta.push(msg::platform(p))
    }
    if v.alight_only {
        meta.push(msg::alight_only().into())
    }
    let clock = expect_context::<crate::app::Clock>().0;
    let details = meta.join(" · ");
    let description = Memo::new(move |_| {
        if let Some(t) = &arrival
            && timestamp(t).is_some_and(|when| when > clock.get())
        {
            msg::arrives(&details, format_time(t))
        } else {
            details.clone()
        }
    });
    let delay = is_delayed(Some(&v.scheduled), &v.time);
    view! {
        <button class="visit" on:click=move |_|nav.open(page.clone())>
            <strong class="visit-time" class:delayed=delay class:struck=v.cancelled>{format_time(&v.time)}</strong>
            <span class="line-chip">{if v.code == "Buss" {msg::bus().to_owned()} else {v.code.clone()}}</span>
            <span class="visit-label"><strong>{destination}</strong><small>{move || description.get()}</small></span>
            <crate::components::icon::Icon name="chevron" />
        </button>
    }
}

#[component]
pub fn StationView(id: String) -> impl IntoView {
    let url = format!("/api/transit/stop?id={}", urlencoding::encode(&id));
    let (station, write) = signal(None::<Station>);
    let (failed, set_failed) = signal(false);
    let expanded = RwSignal::new(false);
    let received = RwSignal::new(0i64);
    let clock = expect_context::<crate::app::Clock>().0;
    spawn_local_scoped_with_cancellation(async move {
        loop {
            if !document().hidden() {
                let data = fetch::<Station>(&url).await;
                set_failed.set(data.is_none());
                if let Some(data) = data {
                    let now = js_sys::Date::now() as i64;
                    received.set(now);
                    if station.with_untracked(|old| old.as_ref() != Some(&data)) {
                        write.set(Some(data))
                    }
                }
                TimeoutFuture::new(16_000).await;
            } else {
                TimeoutFuture::new(2000).await;
            }
        }
    });
    let now = Memo::new(move |_| clock.get().div_euclid(15000));
    let visits = Memo::new(move |_| {
        let _ = now.get();
        let t = clock.get_untracked().max(received.get());
        station.with(|s| {
            s.as_ref().map(|station| {
                let (past, next) = partition(&station.visits, t);
                (
                    past.into_iter().cloned().collect::<Vec<_>>(),
                    next.into_iter().cloned().collect::<Vec<_>>(),
                )
            })
        })
    });
    view! {
        <h1>{move ||station.with(|s|s.as_ref().map(|b|b.name.clone()).unwrap_or_default())}</h1>
        {move || if station.with(Option::is_none){waiting(failed.get())}else{().into_any()}}
        <Show when=move ||station.with(Option::is_some)>
            <div class="station-update" role="status">{move ||{
                let t=received.get();
                if failed.get() || clock.get()-t>45000 {msg::slow_update().into()}else{
                    let date=js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(t as f64));
                    msg::updated(date.get_hours(),date.get_minutes(),date.get_seconds())
                }
            }}</div>
            {move ||visits.with(|value|value.as_ref().map(|(past,next)|{
                let count=past.len();
                let mut notices=Vec::new();
                for v in next{
                    for n in &v.notices{
                        if !notices.contains(&n.text){notices.push(n.text.clone())}
                    }
                }
                view!{
                    <div class="visit-list previous">
                        <button class="previous-toggle" disabled=count==0 aria-expanded=move ||expanded.get().to_string()
                            on:click=move |_|expanded.update(|x|*x = !*x)>
                            <span>{msg::previous_five()}</span><span>{count}</span>
                            <crate::components::icon::Icon name="chevron" />
                        </button>
                        <div class="earlier-visits" hidden=move || !expanded.get()>
                            {past.iter().map(|v|visit_button(v,true)).collect_view()}
                        </div>
                    </div>
                    <h2 class="transit-heading">{msg::next_fifteen()}</h2>
                    <div class="visit-list">
                        {next.is_empty().then(||view!{<p class="no-results">{msg::no_buses()}</p>})}
                        {next.iter().map(|v|visit_button(v,false)).collect_view()}
                    </div>
                    {notices.into_iter().take(3).map(|text|view!{<p class="bulletin">{text}</p>}).collect_view()}
                }
            }))}
            {move ||station.with(|s|s.as_ref().is_some_and(|s|s.truncated)).then(||view!{
                <small>{msg::too_many()}</small>
            })}
        </Show>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_and_predicted_calls_stay_separate_at_the_boundary() {
        let mk = |minute, actual| {
            serde_json::from_value::<Visit>(serde_json::json!({
            "journey":"id","date":"2026-12-16","index":1,"code":"23","destination":"B","scheduled":"",
            "time":format!("2026-12-16T06:{minute:02}:00+01:00"),"actual":actual,"arrived":false,
            "alight_only":false,"realtime":false,"cancelled":false,"notices":[]
        })).unwrap()
        };
        let data = [
            mk(4, true),
            mk(5, true),
            mk(9, false),
            mk(10, true),
            mk(10, false),
            mk(25, false),
            mk(26, false),
        ];
        let (past, next) = partition(&data, timestamp("2026-12-16T06:10:00+01:00").unwrap());
        assert_eq!((past.len(), next.len()), (3, 2));
        assert!(!past[1].actual);
        assert!(next.iter().all(|v| !v.actual));
    }
}
