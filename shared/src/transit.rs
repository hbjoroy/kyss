use super::{LineSummary, Notice};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Station {
    pub name: String,
    pub visits: Vec<Visit>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Visit {
    pub journey: String,
    pub date: String,
    pub index: usize,
    pub code: String,
    pub destination: String,
    pub platform: Option<String>,
    pub scheduled: String,
    pub time: String,
    pub expected_arrival: Option<String>,
    pub actual: bool,
    pub arrived: bool,
    pub alight_only: bool,
    pub realtime: bool,
    pub cancelled: bool,
    pub notices: Vec<Notice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Timetable {
    pub line: LineSummary,
    pub patterns: Vec<Pattern>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pattern {
    pub stops: Vec<Place>,
    pub path: Option<String>,
    pub departures: Vec<Departure>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Place {
    pub id: String,
    pub name: String,
    pub point: [f64; 2],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Departure {
    pub journey: String,
    /// Minutes from the start of the operating day. Can exceed 24 hours.
    pub minute: u32,
    pub second: u32,
}
