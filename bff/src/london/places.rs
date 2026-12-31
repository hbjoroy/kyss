use super::{London, address, valid};
use crate::routes::places::named;
use kyss_shared::{Position, Stop, london::STOP};
use serde_json::Value;

fn street_query(raw: &str) -> Option<String> {
    let text = raw.trim().replace('’', "'");
    let text = text.trim_end_matches('.').trim();
    let (text, district) = text.split_once(',').unwrap_or((text, ""));
    let text = text.trim();
    if text.len() < 3
        || !text.chars().any(char::is_alphabetic)
        || !text
            .chars()
            .all(|c| c.is_alphanumeric() || " '-.&".contains(c))
    {
        return None;
    }
    let street = address::resolve(text).unwrap_or_else(|| match text.split_once(' ') {
        Some((n, street)) if address::house(n) => format!("{} {n}", street.trim()),
        _ => text.to_owned(),
    });
    // TfL expects the house number last. Only remove a borough after a
    // comma for that form. Never add a guessed street type.
    if !district.is_empty() && !street.split_whitespace().last().is_some_and(address::house) {
        return Some(format!("{street} {}", district.trim()));
    }
    Some(street)
}

fn position(p: &Value) -> Option<Position> {
    let point = Position {
        latitude: p["lat"].as_f64()?,
        longitude: p["lon"].as_f64()?,
    };
    point.in_area(true).then_some(point)
}

fn candidates(data: &Value, query: &str) -> Vec<Stop> {
    let mut points = Vec::new();
    if let Some(p) = data.pointer("/journeys/0/legs/0/departurePoint") {
        points.push(p);
    } else if let Some(opts) = data
        .pointer("/fromLocationDisambiguation/disambiguationOptions")
        .and_then(Value::as_array)
    {
        points.extend(
            opts.iter()
                .map(|v| &v["place"])
                .filter(|v| v["naptanId"].is_null()),
        );
        points.sort_by_key(|p| p["placeType"] != "PointOfInterest");
    }
    let words = query.to_lowercase();
    let key = words
        .split(|c: char| !c.is_alphanumeric())
        .find(|s| s.len() > 2 && !s.chars().any(char::is_numeric));
    points
        .into_iter()
        .filter_map(|p| {
            let name = p["commonName"].as_str()?;
            // Ambiguous inputs sometimes return unrelated fuzzy street matches.
            if key.is_some_and(|word| !name.to_lowercase().contains(word)) {
                return None;
            }
            let label = match name.split_once(", ") {
                Some((street, district))
                    if street.starts_with(|c: char| c.is_ascii_digit())
                        && street.bytes().all(|c| !c.is_ascii_lowercase()) =>
                {
                    let street = street
                        .split_whitespace()
                        .map(|word| {
                            let mut chars = word.chars();
                            let first = chars.next().unwrap_or_default();
                            if first.is_ascii_digit() {
                                word.to_string()
                            } else {
                                format!("{first}{}", chars.as_str().to_lowercase())
                            }
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    format!("{street}, {}", district.trim_end_matches(" (London)"))
                }
                _ => name.to_owned(),
            };
            named(&label, position(p)?, true)
        })
        .collect()
}

fn nearby_stops(data: &Value) -> Option<Vec<(Stop, Vec<String>)>> {
    Some(
        data["stopPoints"]
            .as_array()?
            .iter()
            .filter_map(|item| {
                let id = item["naptanId"].as_str()?;
                if !valid(id) {
                    return None;
                }
                let p = position(item)?;
                let name = item["commonName"].as_str()?;
                let modes = item["modes"].as_array()?;
                let mode = [
                    "tube",
                    "elizabeth-line",
                    "overground",
                    "national-rail",
                    "dlr",
                    "tram",
                    "bus",
                ]
                .into_iter()
                .find(|m| modes.iter().any(|x| x == *m))?;
                let towards = item["additionalProperties"]
                    .as_array()
                    .and_then(|a| a.iter().find(|i| i["key"] == "Towards"))
                    .and_then(|i| i["value"].as_str())
                    .filter(|s| !s.is_empty());
                let label = match towards {
                    Some(dir) if mode == "bus" => format!("{name} · mot {dir}"),
                    _ => name.to_owned(),
                };
                let lines = item["lines"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|v| v["name"].as_str())
                    .take(12)
                    .map(str::to_owned)
                    .collect();
                // Keep the individual bay, not the shared interchange ID.
                Some((
                    Stop {
                        id: format!("{STOP}{id}"),
                        name: label,
                        lat: p.latitude,
                        lon: p.longitude,
                        category: Some(mode.into()),
                        quay_id: None,
                    },
                    lines,
                ))
            })
            .collect(),
    )
}

impl London {
    pub async fn lookup_address(&self, raw: &str) -> Option<Vec<Stop>> {
        let Some(q) = street_query(raw) else {
            return Some(vec![]);
        };
        // Journey Planner resolves street names and house numbers. Use one
        // fixed public interchange for the required second endpoint. Expose
        // only the confirmed origin or the 300 disambiguation choices.
        let path = format!(
            "Journey/JourneyResults/{}/to/1000088",
            urlencoding::encode(&q)
        );
        let data: Value = self
            .fetch(
                &path,
                &[
                    ("calcOneDirection", "true"),
                    ("applyHtmlMarkup", "false"),
                    ("alternativeWalking", "false"),
                ],
            )
            .await?;
        Some(candidates(&data, &q))
    }

    pub async fn nearby(&self, p: Position) -> Option<Vec<(Stop, Vec<String>)>> {
        let data: Value = self
            .fetch(
                "StopPoint",
                &[
                    ("lat", &p.latitude.to_string()),
                    ("lon", &p.longitude.to_string()),
                    (
                        "stopTypes",
                        "NaptanPublicBusCoachTram,NaptanMetroStation,NaptanRailStation",
                    ),
                    ("radius", "1000"),
                    ("useStopPointHierarchy", "false"),
                    ("returnLines", "true"),
                ],
            )
            .await?;
        nearby_stops(&data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn short_names_and_uk_house_order() {
        assert_eq!(street_query("Example 45"), street_query("45 Example"));
        assert_eq!(
            street_query("45 Example Road, Fulham").as_deref(),
            Some("Example Road 45")
        );
        assert_eq!(street_query("NW1 6XE").as_deref(), Some("NW16XE"));
        assert!(street_query("../not-an-address").is_none());
        let p = json!({"commonName":"45 EXAMPLE ROAD, Hammersmith (London)","lat":51.5123436,"lon":-0.147896});
        let data = json!({"journeys":[{"legs":[{"departurePoint":p}]}]});
        let hits = candidates(&data, "Example 45");
        assert_eq!(hits[0].id, "TFL:Place:51.51234,-0.14790");
        assert!(candidates(&data, "Randomxyz 182").is_empty());
    }
    #[test]
    fn alternatives_exclude_stops_and_foreign_points() {
        let data = json!({"fromLocationDisambiguation":{"disambiguationOptions":[
            {"place":{"commonName":"British Museum","naptanId":"490G00003794","lat":51.51,"lon":-0.12}},
            {"place":{"commonName":"British Museum","lat":58.1,"lon":8.0}},
            {"place":{"commonName":"Camden, British Museum","lat":51.52,"lon":-0.127}}
        ]}});
        assert_eq!(candidates(&data, "British Museum").len(), 1);
    }
    #[test]
    fn nearby_uses_stop_direction_and_lines() {
        let data = json!({"stopPoints":[{"naptanId":"490013548W","commonName":"Sherbrooke Road","lat":51.481,"lon":-0.210,"modes":["bus"],"lines":[{"name":"211"}],"additionalProperties":[{"key":"Towards","value":"Hammersmith"}]}]});
        let stops = nearby_stops(&data).unwrap();
        assert_eq!(stops[0].0.name, "Sherbrooke Road · mot Hammersmith");
        assert_eq!(stops[0].1, ["211"]);
    }
}
