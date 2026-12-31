//! Explicit second step. Never fan a query out across regions or cache a location.
use crate::{entur::EnturClient, london::London};
use axum::{
    Extension, Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{StatusCode, header::CACHE_CONTROL},
    response::IntoResponse,
    routing::post,
};
use kyss_shared::{
    Position, Stop,
    places::{self, Nearby},
};
use serde::Deserialize;
use std::{collections::HashSet, sync::Arc};
use tokio::sync::Semaphore;

static SLOTS: Semaphore = Semaphore::const_new(5);
type Error = StatusCode;

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Area {
    No,
    London,
}

#[derive(Deserialize)]
struct Search {
    area: Area,
    query: String,
    focus: Option<Position>,
}
#[derive(Deserialize)]
struct Neighbours {
    id: String,
}

pub(crate) fn named(name: &str, p: Position, london: bool) -> Option<Stop> {
    if !p.in_area(london) || name.trim().is_empty() || name.len() > 500 {
        return None;
    }
    let prefix = if london {
        places::LONDON
    } else {
        places::NORWAY
    };
    Some(Stop {
        id: format!("{prefix}{:.5},{:.5}", p.latitude, p.longitude),
        name: name.trim().into(),
        lat: p.latitude,
        lon: p.longitude,
        category: Some("place".into()),
        quay_id: None,
    })
}

fn distance(p: Position, s: &Stop) -> u32 {
    let dy = (p.latitude - s.lat) * 111_200.;
    let dx = (p.longitude - s.lon) * 111_200. * p.latitude.to_radians().cos();
    dx.hypot(dy).round() as u32
}

fn nearest(p: Position, stops: Vec<(Stop, Vec<String>)>) -> Vec<Nearby> {
    let mut seen = HashSet::new();
    let mut result = stops
        .into_iter()
        .filter_map(|(stop, lines)| {
            let metres = distance(p, &stop);
            (metres <= 1200 && seen.insert(stop.id.clone())).then_some(Nearby {
                stop,
                metres,
                lines,
            })
        })
        .collect::<Vec<_>>();
    result.sort_by_key(|s| s.metres);
    result.truncate(8);
    result
}

fn coarse(p: Position) -> Position {
    let round = |x: f64| (x * 20.).round() / 20.;
    Position {
        latitude: round(p.latitude),
        longitude: round(p.longitude),
    }
}

fn rank(places: &mut [Stop], query: &str, focus: Option<Position>) {
    let normalise = |s: &str| {
        s.to_lowercase()
            .replace(',', " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let query = normalise(query);
    places.sort_by_key(|p| {
        let full = normalise(&p.name);
        let street = normalise(p.name.split(',').next().unwrap_or_default());
        let exact = full == query || street == query;
        // Respect a typed city even when the device is elsewhere. Keep
        // provider relevance for ties in the same area.
        (
            !exact,
            focus.map_or(0, |f| distance(f, p) / 20_000),
            !full.starts_with(&query),
        )
    });
}

async fn search(
    State(entur): State<EnturClient>,
    Extension(tfl): Extension<Arc<London>>,
    Json(req): Json<Search>,
) -> Result<impl IntoResponse, Error> {
    let query = req.query.trim();
    if query.chars().count() < 3 || query.len() > 120 || query.chars().any(char::is_control) {
        return Err(Error::BAD_REQUEST);
    }
    let _permit = SLOTS.try_acquire().map_err(|_| Error::TOO_MANY_REQUESTS)?;
    let focus = req
        .focus
        .filter(|p| p.in_area(matches!(req.area, Area::London)))
        .map(coarse);
    let mut places = match req.area {
        Area::London => tfl.lookup_address(query).await,
        Area::No => entur.addresses(query, focus).await,
    }
    .ok_or(Error::BAD_GATEWAY)?;
    rank(&mut places, query, focus);
    let mut seen = HashSet::new();
    places.retain(|p| seen.insert(p.id.clone()));
    places.truncate(6);
    Ok(([(CACHE_CONTROL, "private, no-store")], Json(places)))
}

async fn nearby(
    State(entur): State<EnturClient>,
    Extension(tfl): Extension<Arc<London>>,
    Json(req): Json<Neighbours>,
) -> Result<impl IntoResponse, Error> {
    let p = places::point(&req.id).ok_or(Error::BAD_REQUEST)?;
    let _permit = SLOTS.try_acquire().map_err(|_| Error::TOO_MANY_REQUESTS)?;
    let stops = if req.id.starts_with(places::LONDON) {
        tfl.nearby(p).await
    } else {
        entur.nearby(p).await
    }
    .ok_or(Error::BAD_GATEWAY)?;
    Ok((
        [(CACHE_CONTROL, "private, no-store")],
        Json(nearest(p, stops)),
    ))
}

pub fn router() -> Router<EnturClient> {
    Router::new()
        .route("/places", post(search))
        .route("/places/nearby", post(nearby))
        .layer(DefaultBodyLimit::max(2048))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_address_beats_nearby_poi_and_other_cities() {
        let k = Position {
            latitude: 58.145,
            longitude: 7.995,
        };
        let mut hits = vec![
            named("Børsparken, Kristiansand", k, false).unwrap(),
            named(
                "Rådhusgata 1, Oslo",
                Position {
                    latitude: 59.91,
                    longitude: 10.75,
                },
                false,
            )
            .unwrap(),
            named("Rådhusgata 1, Kristiansand", k, false).unwrap(),
        ];
        rank(&mut hits, "Rådhusgata 1", Some(k));
        assert_eq!(hits[0].name, "Rådhusgata 1, Kristiansand");
        rank(&mut hits, "rådhusgata 1 oslo", Some(k));
        assert_eq!(hits[0].name, "Rådhusgata 1, Oslo");
    }

    #[test]
    fn nearest_keeps_opposite_sides_and_excludes_distant_points() {
        let p = Position {
            latitude: 51.5,
            longitude: -0.13929,
        };
        let item = |lon| {
            (
                named(
                    "High Street",
                    Position {
                        longitude: lon,
                        ..p
                    },
                    true,
                )
                .unwrap(),
                vec!["211".into()],
            )
        };
        let hits = nearest(
            p,
            vec![item(-0.137), item(-0.140), item(-0.140), item(-0.09)],
        );
        assert_eq!(hits.len(), 2);
        assert!(hits[0].metres < hits[1].metres && hits[0].metres < 60);
        assert_eq!(coarse(p).latitude, 51.5);
        assert!(!coarse(p).in_area(false));
    }
}
