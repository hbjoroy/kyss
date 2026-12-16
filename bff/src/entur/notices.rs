//! Entur can publish an SX bulletin on the dated service even when an individual
//! call has no bulletin and its cancellation flag is still false.
use chrono::DateTime;
use kyss_shared::Notice;
use serde::Deserialize;

pub const FIELDS: &str = r#"
fragment bulletin on PtSituationElement {
  creationTime summary { value language } description { value language }
  validityPeriods { startTime endTime }
  affects { ... on AffectedServiceJourney { operatingDay serviceJourney { id } } }
}"#;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Situation {
    creation_time: Option<String>,
    summary: Option<Vec<Text>>,
    description: Option<Vec<Text>>,
    #[serde(default)]
    validity_periods: Vec<Period>,
    #[serde(default)]
    affects: Vec<Affected>,
}

#[derive(Deserialize)]
struct Text {
    language: Option<String>,
    value: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Period {
    start_time: Option<String>,
    end_time: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Affected {
    operating_day: Option<String>,
    service_journey: Option<Ref>,
}

#[derive(Deserialize)]
struct Ref {
    id: String,
}

pub fn seconds(iso: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(iso)
        .ok()
        .map(|d| d.timestamp())
}

fn preferred(values: &Option<Vec<Text>>) -> Option<&str> {
    values
        .as_ref()?
        .iter()
        .filter(|v| !v.value.trim().is_empty())
        .min_by_key(|t| match t.language.as_deref() {
            Some("nn") => 0,
            Some("nb" | "no") => 1,
            None => 2,
            _ => 3,
        })
        .map(|v| v.value.trim())
}

#[derive(Default)]
pub struct Advisories {
    pub messages: Vec<Notice>,
    pub cancelled: bool,
}

pub fn relevant<'a>(
    items: impl Iterator<Item = &'a Situation>,
    run: &str,
    date: &str,
    start: &str,
    end: &str,
) -> Advisories {
    let mut out = Advisories::default();
    let Some((start, end)) = seconds(start).zip(seconds(end)) else {
        return out;
    };
    for item in items {
        let dated = item
            .affects
            .iter()
            .any(|a| a.operating_day.is_some() && a.service_journey.is_some());
        let exact = item.affects.iter().any(|a| {
            a.operating_day.as_deref() == Some(date)
                && a.service_journey.as_ref().is_some_and(|s| s.id == run)
        });
        if dated && !exact {
            continue;
        }
        // A bulletin about this exact run may have been filed after its departure.
        if !exact
            && !item.validity_periods.is_empty()
            && !item.validity_periods.iter().any(|p| {
                p.start_time
                    .as_deref()
                    .is_none_or(|s| seconds(s).is_some_and(|t| t <= end))
                    && p.end_time
                        .as_deref()
                        .is_none_or(|s| seconds(s).is_some_and(|t| t >= start))
            })
        {
            continue;
        }
        let title = preferred(&item.summary);
        let Some(text) = preferred(&item.description).or(title) else {
            continue;
        };
        // Restrict this fallback to the explicit Skyss template on a dated run.
        // General line notices, negations and partial cancellations remain advisory.
        if exact
            && run.starts_with("SKY:")
            && title.is_some_and(|s| {
                s.starts_with("Avgang kl. ") && s.trim_end_matches('.').ends_with(" innstilt")
            })
            && text
                .trim_end_matches('.')
                .ends_with(" er dessverre innstilt")
        {
            out.cancelled = true;
        }
        let notice = Notice {
            text: text.chars().take(700).collect(),
            published: item.creation_time.clone(),
        };
        if !out.messages.contains(&notice) && out.messages.len() < 3 {
            out.messages.push(notice);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_skyss_bulletin_is_scoped_to_that_run_and_day() {
        let s: Situation = serde_json::from_value(serde_json::json!({
            "creationTime":"2026-12-15T07:07:52+01:00",
            "validityPeriods":[{"startTime":"2026-12-15T07:07:00+01:00"}],
            "summary":[{"value":"Avgang kl. 06.32 frå Straume innstilt"}],
            "description":[{"value":"Avgang kl. 06.32 frå Straume terminal er dessverre innstilt."}],
            "affects":[{"operatingDay":"2026-12-15","serviceJourney":{"id":"SKY:ServiceJourney:23"}}]
        })).unwrap();
        let check = |run, date| {
            relevant(
                [&s, &s].into_iter(),
                run,
                date,
                "2026-12-15T06:48:00+01:00",
                "2026-12-15T06:55:00+01:00",
            )
        };
        let m = check("SKY:ServiceJourney:23", "2026-12-15");
        assert!(m.cancelled);
        assert_eq!(m.messages.len(), 1);
        assert!(
            check("SKY:ServiceJourney:23", "2026-12-16")
                .messages
                .is_empty()
        );
        assert!(
            check("SKY:ServiceJourney:24", "2026-12-15")
                .messages
                .is_empty()
        );
    }

    #[test]
    fn line_notice_must_overlap_and_does_not_cancel_a_trip() {
        let s: Situation = serde_json::from_value(serde_json::json!({
            "validityPeriods":[{"startTime":"2026-12-15T12:00:00Z"}],
            "summary":[{"value":"Delar av ruta er innstilt"}]
        }))
        .unwrap();
        let at = |t| {
            relevant(
                [&s].into_iter(),
                "SKY:ServiceJourney:23",
                "2026-12-15",
                t,
                t,
            )
        };
        assert!(at("2026-12-15T12:30:00+01:00").messages.is_empty());
        let m = at("2026-12-15T13:30:00+01:00");
        assert_eq!(m.messages.len(), 1);
        assert!(!m.cancelled);
    }
}
