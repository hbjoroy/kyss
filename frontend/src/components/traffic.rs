use crate::app::Clock;
use crate::components::transit::{Navigation, Page};
use crate::journey::{format_time, is_delayed, timestamp};
use gloo_timers::future::TimeoutFuture;
use kyss_shared::{BoardCall, Leg, TripPattern};
use leptos::prelude::*;
use leptos::task::spawn_local_scoped_with_cancellation;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

pub type Board = ReadSignal<Vec<BoardCall>>;

async fn fetch_board(url: &str) -> Option<Vec<BoardCall>> {
    let response = JsFuture::from(web_sys::window()?.fetch_with_str(url))
        .await
        .ok()?
        .dyn_into::<web_sys::Response>()
        .ok()?;
    if !response.ok() {
        return None;
    }
    let json = JsFuture::from(response.json().ok()?).await.ok()?;
    serde_wasm_bindgen::from_value(json).ok()
}

pub fn observe(stops: Option<(String, String)>) -> (Board, ReadSignal<bool>) {
    let nav = expect_context::<Navigation>();
    let (board, set) = signal(Vec::new());
    let (expired, set_expired) = signal(false);
    if let Some((from, to)) = stops {
        let url = format!(
            "/api/board?from={}&to={}",
            urlencoding::encode(&from),
            urlencoding::encode(&to)
        );
        // A forgotten foreground tab must not keep a stop active indefinitely.
        let until = js_sys::Date::now() + 60. * 60_000.;
        spawn_local_scoped_with_cancellation(async move {
            while js_sys::Date::now() < until {
                if !document().hidden() && !nav.active_untracked() {
                    if let Some(calls) = fetch_board(&url).await {
                        set.set(calls);
                    } else {
                        set.update(|calls| calls.retain(|c| c.cancelled));
                    }
                    TimeoutFuture::new(25_000).await;
                } else {
                    set.update(|calls| calls.retain(|c| c.cancelled));
                    while (document().hidden() || nav.active_untracked())
                        && js_sys::Date::now() < until
                    {
                        TimeoutFuture::new(2500).await;
                    }
                }
            }
            set.update(|calls| calls.retain(|c| c.cancelled));
            set_expired.set(true);
        });
    }
    (board, expired)
}

pub fn same_run(c: &BoardCall, leg: &Leg) -> bool {
    leg.service_journey_id.as_deref() == Some(c.journey.as_str())
        && leg.service_date.as_deref() == Some(c.date.as_str())
        && leg.boarding.as_ref().is_some_and(|b| b.index == c.index)
}

fn earlier(calls: &[BoardCall], now: i64, limit: Option<i64>) -> Option<&BoardCall> {
    calls
        .iter()
        .filter(|c| {
            let Some(t) = timestamp(&c.expected) else {
                return false;
            };
            !c.cancelled
                && c.realtime
                && c.notices.is_empty()
                && t >= now
                && t - now <= 10 * 60_000
                && limit.is_none_or(|l| t < l)
                && timestamp(&c.planned).is_some_and(|a| a < now)
                && is_delayed(Some(&c.planned), &c.expected)
                && c.arrival
                    .as_deref()
                    .and_then(timestamp)
                    .is_some_and(|arrival| arrival > t)
        })
        .min_by_key(|c| timestamp(&c.expected))
}

#[component]
pub fn BoardHighlights(board: Board, trips: Vec<TripPattern>) -> impl IntoView {
    let clock = expect_context::<Clock>();
    let nav = expect_context::<Navigation>();
    let update = Memo::new(move |_| {
        let now = clock.0.get();
        board.with(|calls| {
            let mut first = None;
            for t in &trips {
                if t.legs.iter().any(|l| l.cancelled) {
                    continue;
                }
                let call = t
                    .legs
                    .first()
                    .and_then(|l| calls.iter().find(|c| same_run(c, l)));
                if call.is_some_and(|c| c.cancelled) {
                    continue;
                }
                let start = call
                    .filter(|c| c.realtime)
                    .map_or(&t.start_time, |c| &c.expected);
                if let Some(time) = timestamp(start).filter(|t| *t >= now) {
                    first = Some(first.map_or(time, |v: i64| v.min(time)));
                }
            }
            let listed =
                |c: &BoardCall| trips.iter().any(|t| t.legs.iter().any(|l| same_run(c, l)));
            let missing = calls
                .iter()
                .filter(|c| !listed(c) && (c.cancelled || !c.notices.is_empty()))
                .take(2)
                .cloned()
                .collect::<Vec<_>>();
            let other = earlier(calls, now, first).filter(|c| !listed(c)).cloned();
            (missing, other)
        })
    });
    view! {
        <div class="board-highlights" aria-live="polite">
            {move ||{
                let (missing,other)=update.get();
                view!{
                    {missing.into_iter().map(|c|{
                        let status=if c.cancelled{"innstilt"}else{"avvik"};
                        let title=format!("Linje {} kl. {} · {status}",c.line,format_time(&c.planned));
                        view!{<div class="bulletin" class:cancelled=c.cancelled><strong>{title}</strong>
                            {c.notices.into_iter().map(|n|view!{
                                <span>{n.text}{n.published.map(|t|format!(" · meldt {}",format_time(&t)))}</span>
                            }).collect_view()}
                        </div>}
                    }).collect_view()}
                    {other.map(|c|{
                        let stop=c.platform.map(|p|format!(" · plattform {p}")).unwrap_or_default();
                        let heading=format!("{} · Buss {} {}{}",format_time(&c.expected),c.line,c.headsign,stop);
                        let when=format!("Planlagt {} · framme {}",format_time(&c.planned),format_time(c.arrival.as_deref().unwrap_or_default()));
                        let page=Page::Run{id:c.journey,date:c.date,index:Some(c.index)};
                        view!{<button class="bulletin earlier" on:click=move |_|nav.open(page.clone())>
                            <strong>"Forseinka buss på veg inn"</strong>
                            <span>{heading}</span>
                            <span>{when}</span>
                        </button>}
                    })}
                }
            }}
        </div>
    }
}

/// Group repeated road reports once across the options sharing that corridor.
pub fn road_reports(trips: &[TripPattern]) -> impl IntoView + use<> {
    let mut reports = Vec::new();
    for leg in trips.iter().flat_map(|t| &t.legs) {
        for r in &leg.roads {
            if !reports.contains(r) && reports.len() < 4 {
                reports.push(r.clone())
            }
        }
    }
    (!reports.is_empty()).then(|| {
        let label=if reports.iter().all(|r|r.description.to_lowercase().contains("vegarbeid")){
            "Vegarbeid nær ruta"
        }else{"Trafikkmelding nær ruta"};
        view!{
            <details class="road-info">
                <summary>{label} <span>" · Statens vegvesen"</span></summary>
                {reports.into_iter().map(|r|view!{<p><strong>{r.location}</strong>" "{r.description}</p>}).collect_view()}
            </details>
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_confirmed_buses_still_to_come_before_the_suggested_departure() {
        let c = BoardCall {
            journey: "a".into(),
            date: "2026-12-15".into(),
            index: 2,
            line: "10".into(),
            headsign: "B".into(),
            platform: Some("B".into()),
            planned: "2026-12-15T06:48:00+01:00".into(),
            expected: "2026-12-15T06:54:00+01:00".into(),
            arrival: Some("2026-12-15T07:04:00+01:00".into()),
            cancelled: false,
            realtime: true,
            notices: vec![],
        };
        let now = timestamp("2026-12-15T06:52:00+01:00").unwrap();
        let t = timestamp(&c.expected).unwrap();
        let ok = |c: BoardCall, now, limit| earlier(&[c], now, Some(limit)).is_some();
        assert!(ok(c.clone(), now, t + 60000));
        assert!(!ok(c.clone(), now, t));
        assert!(!ok(c.clone(), t + 1, t + 60000));
        assert!(!ok(
            BoardCall {
                cancelled: true,
                ..c.clone()
            },
            now,
            t + 60000
        ));
        assert!(!ok(
            BoardCall {
                realtime: false,
                ..c.clone()
            },
            now,
            t + 60000
        ));
        assert!(!ok(c, now - 300000, t + 60000));
    }
}
