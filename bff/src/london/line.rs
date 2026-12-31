use super::{London, journey::encode, valid};
use kyss_shared::{
    london::{LondonLine, Route, STOP},
    transit::Place,
};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Network {
    line_name: String,
    stop_point_sequences: Vec<Sequence>,
    ordered_line_routes: Vec<Branch>,
    line_strings: Vec<String>,
}
#[derive(Deserialize)]
struct Sequence {
    #[serde(rename = "stopPoint")]
    stops: Vec<Station>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Station {
    id: String,
    name: String,
    lat: f64,
    lon: f64,
    stop_letter: Option<String>,
}
#[derive(Deserialize)]
struct Branch {
    name: String,
    #[serde(rename = "naptanIds")]
    stops: Vec<String>,
}

// TfL orders the geometries independently of the branches. Require matching
// terminals and compare intermediate points to disambiguate (e.g. via Bank).
fn shape<'a>(stops: &[Place], paths: &'a [Vec<[f64; 2]>]) -> Option<&'a [[f64; 2]]> {
    let distance =
        |p: &Place, q: &[f64; 2]| (p.point[1] - q[1]).abs() + 0.62 * (p.point[0] - q[0]).abs();
    let score = |path: &Vec<[f64; 2]>| {
        if distance(stops.first()?, path.first()?) > 0.003
            || distance(stops.last()?, path.last()?) > 0.003
        {
            return None;
        }
        Some(
            stops
                .iter()
                .step_by((stops.len() / 10).max(1))
                .map(|p| {
                    path.iter()
                        .map(|q| distance(p, q))
                        .fold(f64::INFINITY, f64::min)
                })
                .sum::<f64>(),
        )
    };
    paths
        .iter()
        .filter_map(|p| Some((score(p)?, p.as_slice())))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, path)| path)
}

impl Network {
    fn convert(self) -> Option<LondonLine> {
        let places = self
            .stop_point_sequences
            .into_iter()
            .flat_map(|s| s.stops)
            .filter(|s| valid(&s.id))
            .map(|s| {
                let name = match s
                    .stop_letter
                    .filter(|s| !s.is_empty() && !s.starts_with("->"))
                {
                    Some(letter) => format!("{} · {letter}", s.name),
                    None => s.name,
                };
                let stop = Place {
                    id: format!("{STOP}{}", s.id),
                    name,
                    point: [s.lon, s.lat],
                };
                (s.id, stop)
            })
            .collect::<HashMap<_, _>>();
        let paths = self
            .line_strings
            .iter()
            .filter_map(|s| {
                let mut lines = serde_json::from_str::<Vec<Vec<[f64; 2]>>>(s).ok()?;
                if lines.len() != 1 {
                    return None;
                }
                lines.pop()
            })
            .collect::<Vec<_>>();
        let routes = self
            .ordered_line_routes
            .into_iter()
            .take(60)
            .filter_map(|b| {
                let stops = b
                    .stops
                    .iter()
                    .map(|id| places.get(id).cloned())
                    .collect::<Option<Vec<_>>>()?;
                if stops.len() < 2 {
                    return None;
                }
                let path = shape(&stops, &paths).and_then(|points| encode(points.iter().copied()));
                let name = b
                    .name
                    .replace("&harr;", "→")
                    .replace("&amp;", "&")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                Some(Route { name, stops, path })
            })
            .collect::<Vec<_>>();
        (!routes.is_empty()).then_some(LondonLine {
            code: self.line_name,
            routes,
        })
    }
}

impl London {
    pub(super) async fn line(&self, id: &str) -> Option<LondonLine> {
        self.lines
            .get(id.into(), async {
                let data: Network = self
                    .fetch(
                        &format!("Line/{id}/Route/Sequence/all"),
                        &[("excludeCrowding", "true")],
                    )
                    .await?;
                data.convert()
            })
            .await
            .map(|line| (*line).clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choose_correct_branch_in_spite_of_ambiguous_terminals() {
        let stops = [0., 1., 2.].map(|x| Place {
            id: String::new(),
            name: String::new(),
            point: [x, 51.5],
        });
        let correct = vec![[0., 51.5], [1., 51.5], [2., 51.5]];
        let shapes = [vec![[0., 51.5], [1., 51.7], [2., 51.5]], correct.clone()];
        assert_eq!(shape(&stops, &shapes), Some(correct.as_slice()));
    }
}
