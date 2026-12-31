//! London station groups, route variants and arrival estimates.
//! A prediction is neither a completed departure nor a GPS position.
use crate::transit::Place;
use serde::{Deserialize, Serialize};

pub const STOP: &str = "TFL:Stop:";
pub const LINE: &str = "TFL:Line:";
pub const ADDRESS: &str = "TFL:Address:";

pub fn endpoint(id: &str) -> bool {
    id.starts_with(STOP) || id.starts_with(ADDRESS)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Board {
    pub name: String,
    pub arrivals: Vec<Arrival>,
    pub partial: bool,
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
