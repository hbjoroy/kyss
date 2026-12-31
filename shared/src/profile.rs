//! The sync contract deliberately excludes recent stops, device fixes and sessions.
use crate::{AppData, TimePeriod, TripType};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub trip_types: Vec<TripType>,
    pub min_transfer_minutes: u32,
    pub time_periods: Vec<TimePeriod>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub account: String,
    pub name: String,
    pub revision: Option<String>,
    pub profile: Option<Profile>,
}
impl Profile {
    pub fn from_local(d: &AppData) -> Self {
        Self {
            trip_types: d.trip_types.clone(),
            min_transfer_minutes: d.min_transfer_minutes,
            time_periods: d.time_periods.clone(),
        }
    }
    pub fn apply(self, d: &mut AppData) {
        d.trip_types = self.trip_types;
        d.min_transfer_minutes = self.min_transfer_minutes;
        d.time_periods = self.time_periods;
    }
    pub fn valid(&self, athens: bool) -> bool {
        let mut ids = HashSet::new();
        let ok_stop = |s: &crate::Stop| {
            !s.id.is_empty()
                && s.id.len() <= 1000
                && s.name.len() <= 700
                && (athens || !s.id.starts_with("ATH:"))
                && s.lat.is_finite()
                && s.lon.is_finite()
        };
        self.trip_types.len() <= 80
            && self.time_periods.len() <= 24
            && self.min_transfer_minutes <= 120
            && self.trip_types.iter().all(|t| {
                !t.id.is_empty()
                    && t.id.len() <= 100
                    && ids.insert(&t.id)
                    && t.name.len() <= 500
                    && ok_stop(&t.to_stop)
                    && t.from_stop.stop().is_none_or(ok_stop)
            })
    }
    /// Keep both versions of a genuinely conflicting favourite. A second
    /// merge of an identical route from another device must be a no-op.
    pub fn merge(&self, other: &Self) -> Self {
        let mut result = self.clone();
        for trip in &other.trip_types {
            if result.trip_types.iter().any(|t| {
                let mut existing = t.clone();
                existing.id.clone_from(&trip.id);
                existing == *trip
            }) {
                continue;
            }
            let mut extra = trip.clone();
            let mut suffix = 1;
            while result.trip_types.iter().any(|t| t.id == extra.id) {
                extra.id = format!("{}-{suffix}", trip.id);
                suffix += 1;
            }
            result.trip_types.push(extra);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FavouriteOrigin, Stop};
    #[test]
    fn merge_is_repeatable_and_recents_are_never_uploaded() {
        let stop = Stop {
            id: "NSR:StopPlace:1".into(),
            name: "A".into(),
            lat: 60.,
            lon: 5.,
            quay_id: None,
            category: None,
        };
        let mut d = AppData::default();
        d.recent_stops.push(stop.clone());
        d.trip_types.push(TripType {
            id: "a".into(),
            name: "Heim".into(),
            icon: "bus".into(),
            from_stop: FavouriteOrigin::Here,
            to_stop: stop,
            line_preferences: vec![],
            bus_only: false,
        });
        let a = Profile::from_local(&d);
        let mut b = a.clone();
        b.trip_types[0].name = "Jobb".into();
        let both = a.merge(&b);
        assert!(both.valid(false));
        assert_eq!(both.trip_types.len(), 2);
        assert_eq!(both.merge(&b), both);
        assert!(
            !serde_json::to_string(&both)
                .unwrap()
                .contains("recent_stops")
        );
        both.apply(&mut d);
        assert_eq!(d.recent_stops.len(), 1);
        b.trip_types[0].to_stop.id = "ATH:Stop:oasa:1".into();
        assert!(!b.valid(false));
        assert!(b.valid(true));
    }
}
