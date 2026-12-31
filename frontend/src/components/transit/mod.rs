//! A fragment keeps the original search, scroll position and expanded card mounted.
//! The browser's Back button retraces stop → bus → line just like the toolbar.
use crate::i18n as msg;
mod line;
mod london;
mod run;
mod station;
pub use run::SelectedVisit;

use crate::components::icon::Icon;
use kyss_shared::{Leg, TransportMode};
use leptos::{prelude::*, task::spawn_local_scoped_with_cancellation};
use serde::de::DeserializeOwned;
use urlencoding::{decode, encode};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Stop(String),
    CityLine {
        id: String,
        from: String,
        to: String,
    },
    CityVehicle(String),
    Run {
        id: String,
        date: String,
        index: Option<usize>,
    },
    Line {
        id: String,
        date: String,
        journey: String,
        departures: bool,
    },
}

impl Page {
    pub fn line(leg: &Leg) -> Option<Self> {
        if let Some(line) = leg.line.as_ref().filter(|l| {
            l.id.starts_with(kyss_shared::london::LINE)
                || l.id.starts_with(kyss_shared::athens::LINE)
        }) {
            return Some(Self::CityLine {
                id: line.id.clone(),
                from: leg.from_id.clone().unwrap_or_default(),
                to: leg.to_id.clone().unwrap_or_default(),
            });
        }
        if !matches!(leg.mode, TransportMode::Bus | TransportMode::Coach) {
            return None;
        }
        Some(Self::Line {
            id: leg.line.as_ref()?.id.clone(),
            date: leg.service_date.clone()?,
            journey: leg.service_journey_id.clone()?,
            departures: false,
        })
    }
    pub fn run(leg: &Leg) -> Option<Self> {
        if let Some(id) = leg
            .service_journey_id
            .as_ref()
            .filter(|id| id.starts_with(kyss_shared::athens::RUN))
        {
            return Some(Self::CityVehicle(id.clone()));
        }
        Some(Self::Run {
            id: leg.service_journey_id.clone()?,
            date: leg.service_date.clone()?,
            index: leg.boarding.as_ref().map(|b| b.index),
        })
    }
    fn hash(&self) -> String {
        match self {
            Self::CityLine { id, from, to } => format!(
                "#{}/linje/{}/{}/{}",
                if id.starts_with(kyss_shared::athens::LINE) {
                    "athens"
                } else {
                    "london"
                },
                encode(id),
                encode(from),
                encode(to)
            ),
            Self::CityVehicle(key) => format!(
                "#{}/tur/{}",
                if key.starts_with(kyss_shared::athens::RUN) {
                    "athens"
                } else {
                    "london"
                },
                encode(key)
            ),
            Self::Stop(stop) => format!("#stopp/{}", encode(stop)),
            Self::Run { id, date, index } => format!(
                "#buss/{date}/{}/{}",
                encode(id),
                index.map(|i| i.to_string()).unwrap_or_default()
            ),
            Self::Line {
                id,
                date,
                journey,
                departures,
            } => {
                let suffix = if *departures { "/avgangar" } else { "" };
                format!("#linje/{date}/{}/{}{suffix}", encode(id), encode(journey))
            }
        }
    }
    fn parse(hash: &str) -> Option<Self> {
        let field = |s: &str| {
            decode(s)
                .ok()
                .map(|v| v.into_owned())
                .filter(|s| !s.is_empty() && s.len() <= 200)
        };
        let day = |s: &str| s.parse::<chrono::NaiveDate>().ok().map(|n| n.to_string());
        match hash.split('/').collect::<Vec<_>>().as_slice() {
            ["#london" | "#athens", "linje", id, a, b] => Some(Self::CityLine {
                id: field(id)?,
                from: field(a).unwrap_or_default(),
                to: field(b).unwrap_or_default(),
            }),
            ["#london" | "#athens", "tur", key] => Some(Self::CityVehicle(field(key)?)),
            ["#stopp", id] => Some(Self::Stop(field(id)?)),
            ["#buss", date, id, i] => Some(Self::Run {
                id: field(id)?,
                date: day(date)?,
                index: i.parse().ok(),
            }),
            ["#linje", date, id, journey, tail @ ..] if matches!(tail, [] | ["avgangar"]) => {
                Some(Self::Line {
                    departures: !tail.is_empty(),
                    id: field(id)?,
                    date: day(date)?,
                    journey: field(journey)?,
                })
            }
            _ => None,
        }
    }
    fn current() -> Option<Self> {
        Self::parse(&window().location().hash().ok()?)
    }
    fn athens(&self) -> bool {
        match self {
            Self::CityLine { id, .. } => id.starts_with(kyss_shared::athens::LINE),
            Self::CityVehicle(id) => id.starts_with(kyss_shared::athens::RUN),
            Self::Stop(id) => id.starts_with(kyss_shared::athens::STOP),
            _ => false,
        }
    }
    fn title(&self) -> &'static str {
        match self {
            Self::CityLine { id, .. } if id.starts_with(kyss_shared::athens::LINE) => {
                msg::athens_line()
            }
            Self::CityVehicle(id) if id.starts_with(kyss_shared::athens::RUN) => msg::athens_run(),
            Self::CityLine { .. } => msg::london_line(),
            Self::CityVehicle(_) => msg::london_live_title(),
            Self::Stop(_) => msg::stop(),
            Self::Run { .. } => msg::bus_departure(),
            Self::Line { .. } => msg::bus_line(),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Navigation(RwSignal<Option<Page>>);
impl Navigation {
    pub fn active(self) -> bool {
        self.0.with(Option::is_some)
    }
    pub fn active_untracked(self) -> bool {
        self.0.with_untracked(Option::is_some)
    }
    fn depth(self) -> i32 {
        window()
            .history()
            .ok()
            .and_then(|h| h.state().ok()?.as_string())
            .and_then(|s| s.strip_prefix("kyss-transit-")?.parse::<i32>().ok())
            .unwrap_or(0)
            .max(0)
    }
    pub fn map_target(self, target: &web_sys::Element) -> bool {
        let Some(page) = target
            .get_attribute("data-visit")
            .and_then(|h| Page::parse(&h))
        else {
            return false;
        };
        self.open(page);
        true
    }
    // Keep the selected timetable and variant on Back, without adding a
    // history entry every time the user switches direction.
    fn remember_line(self, selection: Option<&str>, show_times: bool) {
        let Some(Page::Line {
            id, date, journey, ..
        }) = Page::current()
        else {
            return;
        };
        let page = Page::Line {
            id,
            date,
            journey: selection.map(str::to_owned).unwrap_or(journey),
            departures: show_times,
        };
        if let Ok(history) = window().history()
            && let Ok(state) = history.state()
        {
            let _ = history.replace_state_with_url(&state, "", Some(&page.hash()));
        }
    }
    pub fn open(self, page: Page) {
        if self.0.with_untracked(|p| p.as_ref() == Some(&page)) {
            return;
        }
        let hash = page.hash();
        let depth = if self.active_untracked() {
            self.depth() + 1
        } else {
            1
        };
        let Ok(history) = window().history() else {
            return;
        };
        let state = JsValue::from_str(&format!("kyss-transit-{depth}"));
        if history.push_state_with_url(&state, "", Some(&hash)).is_ok() {
            self.0.set(Some(page));
        }
    }
    fn leave(self, all: bool) {
        let Ok(history) = window().history() else {
            return;
        };
        let depth = self.depth();
        if depth > 0 {
            let _ = history.go_with_delta(if all { -depth } else { -1 });
        } else {
            let loc = window().location();
            let url = loc.pathname().unwrap_or_default() + &loc.search().unwrap_or_default();
            let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&url));
            self.0.set(None);
        }
    }
}
pub fn install() {
    let page = RwSignal::new(Page::current());
    let nav = Navigation(page);
    // When entering via a shared link, give "Lukk" a local history entry
    // to return to even after navigating several more levels.
    if let Some(deep_link) = page.get_untracked()
        && nav.depth() == 0
        && let Ok(history) = window().history()
    {
        let loc = window().location();
        let url = loc.pathname().unwrap_or_default() + &loc.search().unwrap_or_default();
        if history
            .replace_state_with_url(&JsValue::NULL, "", Some(&url))
            .is_ok()
        {
            page.set(None);
            nav.open(deep_link);
        }
    }
    provide_context(nav);
    let listener = window_event_listener(leptos::ev::popstate, move |_| {
        let target = Page::current();
        if page.with_untracked(|p| *p != target) {
            page.set(target)
        }
    });
    on_cleanup(move || listener.remove());
}

#[component]
pub fn Explorer() -> impl IntoView {
    let nav = expect_context::<Navigation>();
    move || {
        nav.0.get().map(|page|{
        let title=page.title();
        let access=page.athens().then(|| {
            use crate::components::area::{Area,AreaAccess};
            AreaAccess::new(RwSignal::new(Area::Athens))
        });
        let dialog=NodeRef::<leptos::html::Dialog>::new();
        Effect::new(move |_|{if let Some(el)=dialog.get(){let _=el.show_modal();}});
        view!{
            <dialog node_ref=dialog class="transit" aria-label=title
                on:cancel=move |ev: web_sys::Event|{ev.prevent_default();nav.leave(false)}>
                <div class="transit-toolbar">
                    <button class="text-button" on:click=move |_|nav.leave(false)><Icon name="back"/>{msg::back()}</button>
                    <strong>{title}</strong>
                    <button class="text-button" on:click=move |_|nav.leave(true)>{msg::close()}</button>
                </div>
                <div class="transit-content">
                    {access.map(|access|view!{<crate::components::area::AthensGate access=access/>})}
                    <Show when=move ||access.is_none_or(|check| check.allowed())>
                    {match page.clone(){
                        Page::CityLine{id,from,to}=>view!{<london::RouteView id=id from=from to=to/>}.into_any(),
                        Page::CityVehicle(key)=>view!{<london::ArrivalView id=key vehicle=true/>}.into_any(),
                        Page::Stop(id) if id.starts_with(kyss_shared::london::STOP)||id.starts_with(kyss_shared::athens::STOP)=>view!{<london::ArrivalView id=id vehicle=false/>}.into_any(),
                        Page::Stop(id)=>view!{<station::StationView id=id/>}.into_any(),
                        Page::Line{id,date,journey,departures}=>view!{<line::LineView id=id date=date journey=journey departures=departures/>}.into_any(),
                        Page::Run{id,date,index}=>view!{<run::RunView id=id date=date index=index/>}.into_any(),
                    }}
                    </Show>
                </div>
            </dialog>
        }
    })
    }
}

async fn fetch<T: DeserializeOwned>(url: &str) -> Option<T> {
    let controller = web_sys::AbortController::new().ok()?;
    let options = web_sys::RequestInit::new();
    options.set_signal(Some(&controller.signal()));
    let _deadline = gloo_timers::callback::Timeout::new(14500, move || controller.abort());
    let response = JsFuture::from(window().fetch_with_str_and_init(url, &options))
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
fn load<T: DeserializeOwned + Send + Sync + 'static>(url: String) -> ReadSignal<Option<Option<T>>> {
    let (data, set) = signal(None);
    spawn_local_scoped_with_cancellation(async move { set.set(Some(fetch::<T>(&url).await)) });
    data
}
fn waiting(failed: bool) -> AnyView {
    if failed {
        let nav = expect_context::<Navigation>();
        view!{<p role="alert" class="error-message">{msg::route_error()}
            <button class="text-button" on:click=move |_|{nav.0.update(|_|{}); }>{msg::retry()}</button></p>}.into_any()
    } else {
        view! {<p class="no-results" role="status">{msg::loading_route()}</p>}.into_any()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_preserves_service_date_and_visit_on_a_loop() {
        let page = Page::Run {
            id: "SKY:ServiceJourney:3-1".into(),
            date: "2026-12-16".into(),
            index: Some(4),
        };
        assert_eq!(Page::parse(&page.hash()), Some(page));
        let timetable = Page::Line {
            id: "RUT:Line:31".into(),
            date: "2026-12-16".into(),
            journey: "RUT:ServiceJourney:123".into(),
            departures: true,
        };
        assert_eq!(Page::parse(&timetable.hash()), Some(timetable));
        assert!(Page::parse("#linje/wrong/3/X").is_none());
        for page in [
            Page::Stop("ATH:Stop:stasy:συνταγμα-metro".into()),
            Page::CityLine {
                id: "ATH:Line:oasa:Χ95".into(),
                from: String::new(),
                to: String::new(),
            },
            Page::CityVehicle("ATH:Run:oasa:run:1025_day_4_2179_1915@1915:2026-12-31".into()),
        ] {
            assert!(page.athens());
            assert_eq!(Page::parse(&page.hash()), Some(page));
        }
    }
}
