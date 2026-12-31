//! London station groups, route variants and arrival estimates.
//! A prediction is neither a completed departure nor a GPS position.
use crate::transit::Place;
use serde::{Deserialize, Serialize};

pub const STOP: &str = "TFL:Stop:";
pub const LINE: &str = "TFL:Line:";
pub const ADDRESS: &str = "TFL:Address:";

pub fn endpoint(id: &str) -> bool {
    id.starts_with(STOP) || id.starts_with(ADDRESS) || id.starts_with(crate::places::LONDON)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Board {
    pub name: String,
    pub arrivals: Vec<Arrival>,
    pub partial: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimate: Option<Estimate>,
}

/// A time window and a route corridor. This is not a GPS observation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Estimate {
    pub generated_ms: i64,
    pub expires_ms: i64,
    pub arrival_ms: i64,
    pub travel_ms: i64,
    pub previous: String,
    pub next: String,
    pub sections: Vec<Section>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Section {
    pub to: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Arrival {
    pub stop: String,
    pub name: String,
    pub line: String,
    pub code: String,
    pub towards: String,
    pub platform: String,
    pub expected: String,
    pub location: String,
    pub vehicle: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct LondonLine {
    pub code: String,
    pub routes: Vec<Route>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Route {
    pub name: String,
    pub stops: Vec<Place>,
    pub path: Option<String>,
}
