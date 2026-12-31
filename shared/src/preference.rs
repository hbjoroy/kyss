//! Compare journeys for the same departure search. Use actual arrival instants
//! (including waiting to leave), never add the preference cost to a timetable.
use crate::{JourneyResult, Leg, TransportMode, TripPattern};
use chrono::DateTime;

const CHANGE_SECS: i64 = 6 * 60;

fn seconds(time: &str) -> Option<i64> {
    DateTime::parse_from_rfc3339(time)
        .ok()
        .map(|t| t.timestamp())
}

impl TripPattern {
    pub fn rides(legs: &[Leg]) -> usize {
        legs.iter()
            .filter(|leg| leg.mode != TransportMode::Foot)
            .count()
    }

    pub fn changes(&self) -> usize {
        Self::rides(&self.legs).saturating_sub(1)
    }

    fn arrival(&self) -> Option<i64> {
        if self.legs.iter().any(|l| l.cancelled) {
            return None;
        }
        seconds(&self.end_time)
    }

    fn preference(&self) -> (i64, usize, i64) {
        let changes = self.changes();
        let cost = self
            .arrival()
            .map_or(i64::MAX, |end| end + CHANGE_SECS * changes as i64);
        (cost, changes, seconds(&self.start_time).unwrap_or(i64::MAX))
    }
}

impl JourneyResult {
    pub fn prioritise(&mut self) {
        self.trip_patterns
            .sort_by_cached_key(TripPattern::preference);
    }

    /// Extra time in seconds for the recommended option relative to earliest
    /// arrival. Never count a walking-only itinerary as a transfer alternative.
    pub fn fewer_changes(&self) -> Option<(usize, i64)> {
        let first = self.trip_patterns.first()?;
        if TripPattern::rides(&first.legs) == 0 {
            return None;
        }
        let (arrival, changes) = self
            .trip_patterns
            .iter()
            .filter(|t| TripPattern::rides(&t.legs) > 0)
            .filter_map(|t| Some((t.arrival()?, t.changes())))
            .min()?;
        let extra = first.arrival()? - arrival;
        (extra > 0 && changes > first.changes()).then(|| (changes - first.changes(), extra))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn trip(changes: usize, end: u32) -> TripPattern {
        let time = format!("2026-12-31T16:{end:02}:00Z");
        let legs = (0..=changes)
            .map(|_| {
                json!({
                    "mode":"bus", "from_name":"A","to_name":"B","from_lat":51.48,"from_lon":-0.19,
                    "to_lat":51.49,"to_lon":-0.18,"expected_start":"16:00","expected_end":"16:01"
                })
            })
            .collect::<Vec<_>>();
        serde_json::from_value(json!({"start_time":"2026-12-31T16:00:00Z","end_time":time,
            "duration":60*end,"legs":legs}))
        .unwrap()
    }

    #[test]
    fn ten_minutes_do_not_justify_two_or_three_extra_changes() {
        for count in [1, 2] {
            let mut options = JourneyResult {
                trip_patterns: vec![trip(4, 30), trip(count, 40)],
            };
            options.prioritise();
            assert_eq!(options.trip_patterns[0].changes(), count);
            assert_eq!(options.trip_patterns[0].duration, 2400);
            assert_eq!(options.fewer_changes(), Some((4 - count, 600)));
            assert_eq!(options.trip_patterns[1].duration, 1800);
        }
    }

    #[test]
    fn choose_a_meaningful_time_saving_but_prefer_fewer_on_a_tie() {
        let mut options = JourneyResult {
            trip_patterns: vec![trip(4, 30), trip(2, 42), trip(0, 55)],
        };
        options.prioritise();
        assert_eq!(options.trip_patterns[0].changes(), 2);
        options.trip_patterns[0] = trip(2, 43);
        options.prioritise();
        assert_eq!(options.trip_patterns[0].changes(), 4);
        assert_eq!(options.fewer_changes(), None);
    }

    #[test]
    fn include_waiting_to_leave_and_ignore_walks_and_cancellations() {
        let mut cancelled = trip(0, 5);
        cancelled.legs[0].cancelled = true;
        let mut late = trip(0, 48);
        late.start_time = "2026-12-31T16:38:00Z".into();
        late.duration = 600;
        let mut early = trip(1, 40);
        let mut walk = early.legs[0].clone();
        walk.mode = TransportMode::Foot;
        early.legs.insert(1, walk);
        let mut options = JourneyResult {
            trip_patterns: vec![cancelled, late, early],
        };
        options.prioritise();
        assert_eq!(options.trip_patterns[0].changes(), 1);
        assert!(options.trip_patterns[2].legs[0].cancelled);
        assert_eq!(options.fewer_changes(), None);
    }
}
