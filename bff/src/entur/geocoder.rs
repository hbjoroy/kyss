use super::{ET_CLIENT_NAME, EnturClient};
use kyss_shared::{Position, Stop};
use serde::Deserialize;

const GEOCODER_URL: &str = "https://api.entur.io/geocoder/v1/autocomplete";

/// Raw response feature from EnTur Geocoder (Pelias format)
#[derive(Debug, Deserialize)]
struct GeocoderResponse {
    features: Vec<Feature>,
}

#[derive(Debug, Deserialize)]
struct Feature {
    properties: FeatureProperties,
    geometry: Geometry,
}

#[derive(Debug, Deserialize)]
struct FeatureProperties {
    id: String,
    name: String,
    label: Option<String>,
    layer: Option<String>,
    category: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct Geometry {
    coordinates: Vec<f64>,
}

impl Feature {
    fn point(&self) -> Option<Position> {
        let [longitude, latitude, ..] = self.geometry.coordinates.as_slice() else {
            return None;
        };
        let p = Position {
            latitude: *latitude,
            longitude: *longitude,
        };
        p.in_area(false).then_some(p)
    }
}

impl EnturClient {
    async fn geocode(&self, path: &str, params: &[(&str, String)]) -> Option<Vec<Feature>> {
        let req = self
            .http
            .get(format!("https://api.entur.io/geocoder/v1/{path}"))
            .header("ET-Client-Name", ET_CLIENT_NAME)
            .timeout(std::time::Duration::from_secs(5))
            .query(params);
        Some(
            crate::traffic::read_bounded::<GeocoderResponse>(req, 300_000)
                .await?
                .features,
        )
    }

    pub async fn addresses(&self, query: &str, focus: Option<Position>) -> Option<Vec<Stop>> {
        let mut params = vec![
            ("text", query.into()),
            ("lang", "no".into()),
            ("size", "12".into()),
            ("layers", "address,street,poi".into()),
        ];
        if let Some(p) = focus {
            params.extend([
                ("focus.point.lat", p.latitude.to_string()),
                ("focus.point.lon", p.longitude.to_string()),
            ]);
        }
        Some(
            self.geocode("autocomplete", &params)
                .await?
                .into_iter()
                .filter_map(|f| {
                    let props = &f.properties;
                    if !matches!(props.layer.as_deref(), Some("address" | "street" | "poi")) {
                        return None;
                    }
                    crate::routes::places::named(
                        props.label.as_ref().unwrap_or(&props.name),
                        f.point()?,
                        false,
                    )
                })
                .collect(),
        )
    }

    pub async fn nearby(&self, p: Position) -> Option<Vec<(Stop, Vec<String>)>> {
        let params = [
            ("point.lat", p.latitude.to_string()),
            ("point.lon", p.longitude.to_string()),
            ("layers", "venue".into()),
            ("size", "18".into()),
            ("lang", "no".into()),
        ];
        Some(
            self.geocode("reverse", &params)
                .await?
                .into_iter()
                .filter_map(|f| {
                    let p = f.point()?;
                    let props = f.properties;
                    if !super::board::stop_id(&props.id) {
                        return None;
                    }
                    Some((
                        Stop {
                            id: props.id,
                            name: props.name,
                            lat: p.latitude,
                            lon: p.longitude,
                            category: props.category.and_then(|c| c.into_iter().next()),
                            quay_id: None,
                        },
                        vec![],
                    ))
                })
                .collect(),
        )
    }

    pub async fn search_stops(
        &self,
        query: &str,
        lat: Option<f64>,
        lon: Option<f64>,
    ) -> Result<Vec<Stop>, String> {
        let mut url = format!(
            "{}?text={}&lang=no&size=10&layers=venue",
            GEOCODER_URL,
            urlencoding::encode(query)
        );

        if let (Some(lat), Some(lon)) = (lat, lon) {
            url.push_str(&format!("&focus.point.lat={}&focus.point.lon={}", lat, lon));
        }

        let resp = self
            .http
            .get(&url)
            .header("ET-Client-Name", ET_CLIENT_NAME)
            .send()
            .await
            .map_err(|e| format!("Geocoder request failed: {}", e))?;

        let geocoder_resp: GeocoderResponse = resp
            .json()
            .await
            .map_err(|e| format!("Geocoder parse failed: {}", e))?;

        let stops = geocoder_resp
            .features
            .into_iter()
            .filter(|f| f.properties.layer.as_deref() == Some("venue"))
            .map(|f| {
                let (lon, lat) = if f.geometry.coordinates.len() >= 2 {
                    (f.geometry.coordinates[0], f.geometry.coordinates[1])
                } else {
                    (0.0, 0.0)
                };

                Stop {
                    id: f.properties.id.clone(),
                    name: f.properties.label.unwrap_or(f.properties.name),
                    lat,
                    lon,
                    quay_id: None,
                    category: f.properties.category.and_then(|c| c.into_iter().next()),
                }
            })
            .collect();

        Ok(stops)
    }
}
