use kyss_shared::{Leg, TransportMode};
use leptos::prelude::*;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(module = "/src/components/route_map.js")]
extern "C" {
    #[wasm_bindgen(js_name = mapEnabled)]
    pub fn map_enabled() -> bool;
    #[wasm_bindgen(js_name = mapAvailable)]
    pub fn map_available() -> bool;
}

#[derive(Clone, Copy)]
pub struct MapState {
    pub ready: RwSignal<bool>,
    pub selected: RwSignal<Option<String>>,
}

/// Position updates have their own lifetime. Refresh the time window when
/// estimated calls change without replacing the map or the selected stop.
pub fn services(legs: &[Leg]) -> String {
    let trips = legs
        .iter()
        .filter_map(|leg| {
            if leg.cancelled {return None;}
            let mode = match leg.mode {
                TransportMode::Bus | TransportMode::Coach => "Buss",
                TransportMode::Tram => "Bane",
                _ => return None,
            };
            if leg.mode==TransportMode::Bus &&
                let Some(line)=leg.line.as_ref().filter(|l|l.id.starts_with(kyss_shared::london::LINE)) {
                let from=leg.from_id.as_ref()?;
                let to=leg.to_id.as_ref()?;
                if ![from,to].iter().all(|id|id.starts_with("TFL:Stop:4900")) {return None;}
                let start=crate::journey::timestamp(&leg.expected_start)?;
                return Some(serde_json::json!({
                    "id": format!("{}-{from}-{start}",line.id),
                    "london":true, "line":line.id,"from":from,"to":to,
                    "code":line.public_code,"start":start,"end":crate::journey::timestamp(&leg.expected_end)?
                }));
            }
            Some(serde_json::json!({
                "id": leg.service_journey_id.as_ref()?,
                "date": leg.service_date.as_ref()?,
                "mode": mode,
                "code": leg.line.as_ref().map(|line| line.public_code.as_str()).unwrap_or(""),
                "start": crate::journey::timestamp(&leg.expected_start)?,
                "arrival": leg.boarding.as_ref().and_then(|b| b.expected_arrival.as_deref()).and_then(crate::journey::timestamp),
                "approach": leg.boarding.as_ref().and_then(|b| b.approach.as_ref()),
                "end": crate::journey::timestamp(&leg.expected_end)?,
            }))
        })
        .collect();
    serde_json::Value::Array(trips).to_string()
}

/// Parallel to the rendered points, including places with no public stop ID.
/// The map can report a local index without attaching identifiers to GeoJSON.
pub fn stop_ids(legs: &[Leg]) -> String {
    let ids = legs
        .iter()
        .flat_map(|leg| {
            std::iter::once(leg.from_id.as_deref())
                .chain(
                    leg.intermediate_stops
                        .iter()
                        .filter(|s| s.position.is_some())
                        .map(|s| s.stop_id.as_deref()),
                )
                .chain(std::iter::once(leg.to_id.as_deref()))
        })
        .collect::<Vec<_>>();
    serde_json::json!(ids).to_string()
}

/// Only pass geometry to the renderer. In particular, no favourite names,
/// times or trip IDs are needed to draw the route.
pub fn map_data(legs: &[Leg]) -> Option<String> {
    let mut routes = Vec::new();
    for leg in legs {
        let path = leg.polyline.as_deref().filter(|s| !s.is_empty())?;
        let mut stops = vec![[leg.from_lon, leg.from_lat]];
        stops.extend(leg.intermediate_stops.iter().filter_map(|s| s.position));
        stops.push([leg.to_lon, leg.to_lat]);
        routes.push(serde_json::json!({
            "path": path, "walk": leg.mode == TransportMode::Foot, "stops": stops
        }));
    }
    (!routes.is_empty()).then(|| serde_json::Value::Array(routes).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn leg() -> Leg {
        serde_json::from_value(json!({
            "mode": "tram", "from_name":"A", "to_name":"C",
            "from_lat":60.32, "from_lon":5.35, "to_lat":60.39, "to_lon":5.33,
            "expected_start":"21:00", "expected_end":"21:25",
            "intermediate_stops":[{"name":"B", "position":[5.34,60.35]}]
        }))
        .unwrap()
    }

    #[test]
    fn no_invented_line_if_any_leg_is_missing() {
        let mut rail = leg();
        rail.polyline = Some("path".into());
        assert!(map_data(&[]).is_none());
        assert!(map_data(&[rail, leg()]).is_none());
    }

    #[test]
    fn stop_ids_skip_missing_coordinates_but_keep_unidentified_points() {
        let mut first = leg();
        first.intermediate_stops[0].position = None;
        first.to_id = Some("A".into());
        let mut second = leg();
        second.from_id = Some("A".into());
        second.intermediate_stops[0].stop_id = Some("B".into());
        assert_eq!(stop_ids(&[first, second]), r#"[null,"A","A","B",null]"#);
    }

    #[test]
    fn map_receives_only_shape_and_longitude_first_stops() {
        let mut rail = leg();
        rail.polyline = Some("route".into());
        let mut walk = leg();
        walk.mode = TransportMode::Foot;
        walk.polyline = Some("walk".into());
        walk.intermediate_stops.clear();
        let data = map_data(&[rail, walk]).unwrap();
        let actual: Value = serde_json::from_str(&data).unwrap();
        assert_eq!(
            actual,
            json!([
                {"path":"route","walk":false,"stops":[[5.35,60.32],[5.34,60.35],[5.33,60.39]]},
                {"path":"walk","walk":true,"stops":[[5.35,60.32],[5.33,60.39]]}
            ])
        );
    }
}
