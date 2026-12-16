use super::{EnturClient, Line, Quay, Shape};
use chrono::{NaiveDate, NaiveTime, Timelike};
use kyss_shared::transit::{Departure, Pattern, Timetable};
use serde::Deserialize;
use serde_json::json;

// Keep each journey pattern distinct, including short turns and loops. Read
// scheduled times, never today's prediction, to find a repeated timetable.
const QUERY: &str = r#"
query Schedule($id:ID!, $date:Date!){
  line(id:$id){
    id name publicCode transportMode
    journeyPatterns {
      pointsOnLink { points }
      quays { latitude longitude stopPlace { id name } }
      serviceJourneysForDate(date:$date) {
        id passingTimes { d:departure { t:time n:dayOffset } }
      }
    }
  }
}"#;

#[derive(Deserialize)]
struct Data {
    line: Option<Schedule>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Schedule {
    #[serde(flatten)]
    line: Line,
    journey_patterns: Vec<Variant>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Variant {
    quays: Vec<Quay>,
    points_on_link: Option<Shape>,
    service_journeys_for_date: Vec<Run>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Run {
    id: String,
    passing_times: Vec<Passing>,
}
#[derive(Deserialize)]
struct Passing {
    d: Option<LocalTime>,
}
#[derive(Deserialize)]
struct LocalTime {
    t: NaiveTime,
    n: u32,
}

impl Run {
    fn departure(self) -> Option<Departure> {
        let local = self.passing_times.first()?.d.as_ref()?;
        let second = local.t.num_seconds_from_midnight() + local.n.checked_mul(86400)?;
        Some(Departure {
            journey: self.id,
            minute: second / 60,
            second: second % 60,
        })
    }
}

impl Variant {
    fn pattern(self) -> Option<Pattern> {
        let mut departures: Vec<_> = self
            .service_journeys_for_date
            .into_iter()
            .filter_map(Run::departure)
            .collect();
        if self.quays.len() < 2 || departures.is_empty() {
            return None;
        }
        departures.sort_by_key(|d| (d.minute, d.second));
        Some(Pattern {
            stops: self.quays.into_iter().map(Into::into).collect(),
            path: self.points_on_link.and_then(|s| s.points),
            departures,
        })
    }
}

impl EnturClient {
    pub async fn timetable(&self, id: &str, date: NaiveDate) -> Option<Timetable> {
        let s = self
            .transit_query::<Data>(QUERY, json!({"id":id,"date":date}), 6_000_000)
            .await?
            .line?;
        let mut patterns: Vec<_> = s
            .journey_patterns
            .into_iter()
            .filter_map(Variant::pattern)
            .collect();
        patterns.sort_by_key(|p| std::cmp::Reverse(p.departures.len()));
        Some(Timetable {
            line: s.line.summary(),
            patterns,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn after_midnight_belongs_to_the_original_operating_day() {
        let run: Run = serde_json::from_value(
            json!({"id":"night","passingTimes":[{"d":{"t":"00:12:30","n":1}}]}),
        )
        .unwrap();
        let d = run.departure().unwrap();
        assert_eq!((d.minute, d.second), (1452, 30));
    }
}
