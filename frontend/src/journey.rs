use crate::components::area::Area;
use chrono::{DateTime, FixedOffset};
use gloo_timers::callback::Timeout;
use kyss_shared::{
    JourneyOrigin, JourneyRequest, JourneyResult, Leg, Position, TransportMode, TripPattern,
};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen::prelude::wasm_bindgen(module = "/src/origin.js")]
extern "C" {
    #[wasm_bindgen(catch, js_name = placeFocus)]
    async fn place_focus(ask: bool) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
    #[wasm_bindgen(catch, js_name = readOrigin)]
    async fn read_origin() -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>;
}

pub async fn search_focus(area: Area, ask: bool) -> Option<Position> {
    let p: Position = serde_wasm_bindgen::from_value(place_focus(ask).await.ok()?).ok()?;
    p.in_area(area == Area::London).then_some(p)
}

#[derive(serde::Deserialize)]
struct Fix {
    #[serde(flatten)]
    position: Position,
    accuracy: u32,
}

pub async fn current_origin(area: Area) -> Result<(JourneyOrigin, u32), String> {
    let value = read_origin().await.map_err(|e| {
        e.as_string()
            .unwrap_or_else(|| "Fann ikkje posisjonen din. Vel eit stopp.".into())
    })?;
    let Fix { position, accuracy } = serde_wasm_bindgen::from_value(value)
        .map_err(|_| "Fann ikkje posisjonen din. Prøv igjen.")?;
    let valid = if area == Area::Athens {
        kyss_shared::athens::in_area(position)
    } else {
        position.in_area(area == Area::London)
    };
    if !valid {
        return Err(format!(
            "Posisjonen er utanfor {}. Endre reiseområde eller vel eit stopp.",
            area.label()
        ));
    }
    Ok((JourneyOrigin::Position(position), accuracy))
}

pub enum JourneyScope {
    Favourite,
    Search,
}

/// Both favourite previews and full searches use the same transfer setting and ordering.
pub async fn fetch_journey(
    from: JourneyOrigin,
    to: &str,
    date_time: Option<&str>,
    transfer_minutes: u32,
    bus_only: bool,
    scope: JourneyScope,
) -> Result<JourneyResult, String> {
    let area = Area::of(to);
    let address = kyss_shared::places::is_place;
    let has_address = address(to) || matches!(&from,JourneyOrigin::Stop(id) if address(id));
    if let JourneyOrigin::Stop(id) = &from
        && Area::of(id) != area
    {
        return Err("Vel to stopp i same reiseområde.".into());
    }
    let (count, include_geometry) = match scope {
        JourneyScope::Favourite => (3, false),
        JourneyScope::Search => (
            5,
            if area != Area::Norway {
                crate::components::route_map::map_available()
            } else {
                crate::components::route_map::map_enabled()
            },
        ),
    };
    let body = serde_json::to_string(&JourneyRequest {
        from,
        to: to.into(),
        date_time: date_time.map(str::to_owned),
        num_results: Some(count),
        include_geometry,
        bus_only,
        include_traffic: matches!(scope, JourneyScope::Search),
        min_transfer_minutes: Some(transfer_minutes),
    })
    .map_err(|e| e.to_string())?;
    let controller = web_sys::AbortController::new().map_err(|_| "Klarte ikkje starte søket")?;
    let opts = web_sys::RequestInit::new();
    opts.set_method("POST");
    opts.set_body(&body.into());
    opts.set_signal(Some(&controller.signal()));
    let request = web_sys::Request::new_with_str_and_init(
        if area == Area::Athens {
            "/api/athens/journey"
        } else {
            "/api/journey"
        },
        &opts,
    )
    .map_err(|_| "Ugyldig søk")?;
    request
        .headers()
        .set("Content-Type", "application/json")
        .map_err(|_| "Ugyldig søk")?;
    let _timeout = Timeout::new(15_000, move || controller.abort());
    let response = JsFuture::from(web_sys::window().unwrap().fetch_with_request(&request))
        .await
        .map_err(|_| "Ingen kontakt med reiseplanleggjaren. Prøv igjen.")?
        .dyn_into::<web_sys::Response>()
        .map_err(|_| "Ugyldig svar")?;
    if area == Area::Athens && matches!(response.status(), 401 | 403) {
        return Err("Tilgangen til Aten er utløpt. Gå til framsida og logg inn på nytt.".into());
    }
    if !response.ok() {
        return Err("Klarte ikkje hente avgangar. Prøv igjen.".into());
    }
    let json = JsFuture::from(response.json().map_err(|_| "Ugyldig svar")?)
        .await
        .map_err(|_| "Ingen reisedata. Prøv igjen.")?;
    let result: JourneyResult =
        serde_wasm_bindgen::from_value(json).map_err(|_| "Klarte ikkje lese avgangane.")?;
    if result.trip_patterns.is_empty() && has_address {
        return Err("Fann inga reise til eller frå adressa. Prøv eit stopp i nærleiken.".into());
    }
    // The planner balances arrival time and transfers before limiting the list.
    Ok(result)
}

pub fn timestamp(iso: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(iso)
        .ok()
        .map(|t| t.timestamp_millis())
}

pub fn format_time(iso: &str) -> String {
    iso.split_once('T')
        .and_then(|(_, time)| time.get(..5))
        .unwrap_or(iso)
        .to_owned()
}

pub fn duration(seconds: i64) -> String {
    let minutes = (seconds.max(0) + 30) / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} t"),
        (h, m) => format!("{h} t {m} min"),
    }
}

pub fn is_delayed(aimed: Option<&str>, expected: &str) -> bool {
    let minute = |s: &str| timestamp(s).map(|ms| ms.div_euclid(60_000));
    aimed
        .and_then(minute)
        .zip(minute(expected))
        .is_some_and(|(a, e)| e > a)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    Walk,
    Direct,
    Changes(usize),
}

impl Connection {
    pub fn between(legs: &[Leg]) -> Self {
        match TripPattern::rides(legs) {
            0 => Self::Walk,
            1 => Self::Direct,
            n => Self::Changes(n - 1),
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Walk => "Til fots".into(),
            Self::Direct => "Direkte".into(),
            Self::Changes(n) => format!("{n} byte"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DepartureNote {
    Cancelled,
    Advisory,
    Planned(String),
    Timetable,
}
impl DepartureNote {
    pub fn label(&self) -> String {
        match self {
            Self::Cancelled => "Innstilt".into(),
            Self::Advisory => "Sjå avvik".into(),
            Self::Planned(t) => format!("Planlagt {t}"),
            Self::Timetable => "Rutetid".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Departure {
    pub time: DateTime<FixedOffset>,
    pub connection: Connection,
    pub note: Option<DepartureNote>,
}

impl Departure {
    pub fn from_trip(trip: &TripPattern) -> Option<Self> {
        // The time on the card may be the start of a walk to the first stop.
        let first = trip.legs.first().filter(|l| l.mode != TransportMode::Foot);
        let note = if trip.legs.iter().any(|l| l.cancelled) {
            Some(DepartureNote::Cancelled)
        } else if trip.legs.iter().any(|l| !l.notices.is_empty()) {
            Some(DepartureNote::Advisory)
        } else {
            first.and_then(|leg| {
                if let Some(aimed) = leg
                    .aimed_start
                    .as_deref()
                    .filter(|a| is_delayed(Some(a), &leg.expected_start))
                {
                    Some(DepartureNote::Planned(format_time(aimed)))
                } else if leg.boarding.as_ref().is_some_and(|b| !b.realtime) {
                    Some(DepartureNote::Timetable)
                } else {
                    None
                }
            })
        };
        Some(Self {
            note,
            time: DateTime::parse_from_rfc3339(&trip.start_time).ok()?,
            connection: Connection::between(&trip.legs),
        })
    }

    pub fn relative(&self, now_ms: i64) -> Option<String> {
        let left = self.time.timestamp_millis() - now_ms;
        if left < 0 {
            return None;
        }
        let minutes = left / 60_000;
        Some(match minutes {
            0 => "No".into(),
            1..=59 => format!("Om {minutes} min"),
            _ => {
                let now =
                    DateTime::from_timestamp_millis(now_ms)?.with_timezone(self.time.offset());
                match (self.time.date_naive() - now.date_naive()).num_days() {
                    0 => format!("Om {}", duration(left / 1000)),
                    1 => "I morgon".into(),
                    _ => self.time.format("%d.%m.").to_string(),
                }
            }
        })
    }
}

/// Stops between calls on one vehicle are not transfers. Combine walks and waits
/// into the single interval between alighting and boarding the next vehicle.
#[derive(Debug, PartialEq)]
pub enum Segment {
    Ride(i64),
    Gap(i64),
}

pub fn segments(trip: &TripPattern) -> Vec<Segment> {
    let mut track = Vec::new();
    let mut cursor = timestamp(&trip.start_time);
    for leg in trip.legs.iter().filter(|l| l.mode != TransportMode::Foot) {
        let start = timestamp(&leg.expected_start);
        let end = timestamp(&leg.expected_end);
        if let Some((start, prev)) = start.zip(cursor)
            && (start > prev || !track.is_empty())
        {
            track.push(Segment::Gap((start - prev).max(0)));
        }
        track.push(Segment::Ride(
            end.zip(start).map_or(1, |(e, s)| (e - s).max(1)),
        ));
        cursor = end;
    }
    if let Some((end, prev)) = timestamp(&trip.end_time).zip(cursor)
        && end > prev
    {
        track.push(Segment::Gap(end - prev));
    }
    track
}

/// Include any walk between the arrival and the next boarding in the transfer time.
pub fn transfer_summary(legs: &[Leg]) -> String {
    let rides = legs
        .iter()
        .filter(|l| l.mode != TransportMode::Foot)
        .collect::<Vec<_>>();
    rides
        .windows(2)
        .map(|pair| {
            let place = &pair[1].from_name;
            let transfer = timestamp(&pair[1].expected_start).zip(timestamp(&pair[0].expected_end));
            match transfer {
                Some((start, end)) if start < end => format!("{place} · for kort bytetid"),
                Some((start, end)) if start - end < 60_000 => {
                    format!("{place} · under 1 min bytetid")
                }
                Some((start, end)) => format!("{place} · {} min bytetid", (start - end) / 60_000),
                None => format!("Byte på {place}"),
            }
        })
        .collect::<Vec<_>>()
        .join(" / ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trip(legs: &[(&str, u32, u32)]) -> TripPattern {
        let time = |minute| format!("2026-12-14T20:{minute:02}:00+01:00");
        serde_json::from_value(serde_json::json!({
            "start_time":time(0), "end_time":time(30), "duration":1800,
            "legs": legs.iter().map(|(mode,start,end)|serde_json::json!({
                "mode": mode, "expected_start":time(*start), "expected_end":time(*end),
                "from_name":"A", "to_name":"B", "from_lat":0,"from_lon":0,
                "to_lat":0,"to_lon":0, "intermediate_stops":[]
            })).collect::<Vec<_>>()
        }))
        .unwrap()
    }

    #[test]
    fn walks_and_waits_are_one_transfer_interval() {
        let t = trip(&[("tram", 0, 10), ("foot", 10, 12), ("bus", 15, 30)]);
        assert_eq!(Connection::between(&t.legs), Connection::Changes(1));
        assert_eq!(transfer_summary(&t.legs), "A · 5 min bytetid");
        assert_eq!(
            segments(&t),
            [
                Segment::Ride(600000),
                Segment::Gap(300000),
                Segment::Ride(900000)
            ]
        );
    }

    #[test]
    fn walking_to_or_from_one_vehicle_does_not_count_as_a_change() {
        let t = trip(&[("foot", 0, 5), ("rail", 5, 25), ("foot", 25, 30)]);
        assert_eq!(Connection::between(&t.legs), Connection::Direct);
        assert_eq!(
            segments(&t),
            [
                Segment::Gap(300000),
                Segment::Ride(1200000),
                Segment::Gap(300000)
            ]
        );
        assert_eq!(
            Connection::between(&trip(&[("foot", 0, 30)]).legs),
            Connection::Walk
        );
    }

    #[test]
    fn consecutive_rides_and_multiple_changes() {
        let t = trip(&[("bus", 0, 10), ("tram", 10, 15), ("rail", 20, 30)]);
        assert_eq!(Connection::between(&t.legs), Connection::Changes(2));
        assert_eq!(segments(&t).len(), 5);
        assert_eq!(duration(15900), "4 t 25 min");
    }

    #[test]
    fn only_show_later_times_in_a_different_display_minute_as_delayed() {
        let planned = Some("2026-12-14T21:30:10+01:00");
        assert!(!is_delayed(planned, "2026-12-14T21:30:50+01:00"));
        assert!(!is_delayed(planned, "2026-12-14T21:29:00+01:00"));
        assert!(is_delayed(planned, "2026-12-14T21:31:00+01:00"));
    }

    #[test]
    fn a_bus_delay_is_not_the_planned_start_of_a_walk() {
        let mut t = trip(&[("foot", 0, 5), ("bus", 10, 30)]);
        t.legs[1].aimed_start = Some("2026-12-14T20:06:00+01:00".into());
        assert_eq!(Departure::from_trip(&t).unwrap().note, None);
        t.legs.remove(0);
        t.start_time = t.legs[0].expected_start.clone();
        assert_eq!(
            Departure::from_trip(&t).unwrap().note,
            Some(DepartureNote::Planned("20:06".into()))
        );
    }

    #[test]
    fn passed_departures_are_skipped_and_dates_respect_offsets() {
        let d = Departure::from_trip(&trip(&[("tram", 0, 30)])).unwrap();
        let now = d.time.timestamp_millis();
        assert_eq!(d.relative(now + 1), None);
        assert_eq!(d.relative(now - 59000).as_deref(), Some("No"));
        assert_eq!(d.relative(now - 600000).as_deref(), Some("Om 10 min"));
        assert_eq!(d.relative(now - 86400000).as_deref(), Some("I morgon"));
    }
}
