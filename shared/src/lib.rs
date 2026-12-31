use serde::{Deserialize, Serialize};

// --- Stop ---

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Stop {
    /// NSR StopPlace or TfL NaPTAN ID with optional journey planner code.
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// Optional quay ID for direction-specific selection
    pub quay_id: Option<String>,
    /// e.g. "onstreetBus", "railStation"
    pub category: Option<String>,
}

// --- Trip Type (user-saved search) ---

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TripType {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub from_stop: Stop,
    pub to_stop: Stop,
    pub line_preferences: Vec<LinePreference>,
    #[serde(default)]
    pub bus_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LinePreference {
    pub line_id: String,
    pub line_name: String,
    pub line_code: String,
    pub preferred: bool,
}

// --- Journey request/response (app-level DTOs) ---

/// Only a search can have a coordinate origin. Saved routes and recent
/// selections continue to use Stop. Existing clients send a stop ID string.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum JourneyOrigin {
    Stop(String),
    Position(Position),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Position {
    pub latitude: f64,
    pub longitude: f64,
}

impl Position {
    /// Coarse service bounds prevent accidentally sending a fix to a planner
    /// for another region. The planner chooses the actual stop.
    pub fn in_area(self, london: bool) -> bool {
        let Self {
            latitude: lat,
            longitude: lon,
        } = self;
        if london {
            (51.2..=51.85).contains(&lat) && (-0.65..=0.35).contains(&lon)
        } else {
            ((57.7..=71.3).contains(&lat) && (4.0..=31.4).contains(&lon))
                || ((74.0..=81.0).contains(&lat) && (9.0..=35.0).contains(&lon))
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JourneyRequest {
    pub from: JourneyOrigin,
    pub to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_time: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_results: Option<u32>,
    /// Minimum transfer gap in minutes (sent as transferSlack in seconds to EnTur)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_transfer_minutes: Option<u32>,
    /// Only full journey searches on map-capable clients need the shape.
    #[serde(default)]
    pub include_geometry: bool,
    /// Only an explicit search activates road reports. Independent of WebGL.
    #[serde(default)]
    pub include_traffic: bool,
    #[serde(default)]
    pub bus_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JourneyResult {
    pub trip_patterns: Vec<TripPattern>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TripPattern {
    /// ISO-8601 with timezone
    pub start_time: String,
    pub end_time: String,
    /// Duration in seconds
    pub duration: i64,
    pub legs: Vec<Leg>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Leg {
    pub mode: TransportMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_id: Option<String>,
    pub from_name: String,
    pub to_name: String,
    pub from_lat: f64,
    pub from_lon: f64,
    pub to_lat: f64,
    pub to_lon: f64,
    /// Entur pointsOnLink, encoded polyline with five decimal places.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub polyline: Option<String>,
    /// ISO-8601 expected departure
    pub expected_start: String,
    /// ISO-8601 expected arrival
    pub expected_end: String,
    /// Aimed (scheduled) departure
    pub aimed_start: Option<String>,
    /// Aimed (scheduled) arrival
    pub aimed_end: Option<String>,
    pub line: Option<LineSummary>,
    /// Human-readable destination (e.g. "Ljabru")
    pub destination: Option<String>,
    /// EnTur service journey ID for real-time updates
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_journey_id: Option<String>,
    /// Operating day for the service, including trips crossing midnight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boarding: Option<Boarding>,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<Notice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roads: Vec<RoadReport>,
    /// Intermediate stops with times (transit legs only)
    #[serde(default)]
    pub intermediate_stops: Vec<IntermediateStop>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub published: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RoadReport {
    pub location: String,
    pub description: String,
}

/// Only calls serving the requested destination after this particular visit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BoardCall {
    pub journey: String,
    pub date: String,
    pub index: usize,
    pub line: String,
    pub headsign: String,
    pub platform: Option<String>,
    pub planned: String,
    pub expected: String,
    pub arrival: Option<String>,
    pub cancelled: bool,
    pub realtime: bool,
    pub notices: Vec<Notice>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LineSummary {
    pub id: String,
    pub public_code: String,
    pub name: String,
}

/// Boarding is at a particular visit, even if a line visits a stop twice.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Boarding {
    pub index: usize,
    pub expected_arrival: Option<String>,
    pub realtime: bool,
    /// Frontend cache of the links preceding this stop, loaded on expansion.
    #[serde(skip)]
    pub approach: Option<Vec<String>>,
}

/// An intermediate stop along a transit leg with arrival/departure times.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct IntermediateStop {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_id: Option<String>,
    #[serde(default)]
    pub cancelled: bool,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realtime: Option<bool>,
    /// GeoJSON order, longitude then latitude. Absent on realtime updates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f64; 2]>,
    /// ISO-8601 aimed (scheduled) arrival
    pub aimed_arrival: Option<String>,
    /// ISO-8601 expected (real-time) arrival
    pub expected_arrival: Option<String>,
    /// ISO-8601 aimed (scheduled) departure
    pub aimed_departure: Option<String>,
    /// ISO-8601 expected (real-time) departure
    pub expected_departure: Option<String>,
}

/// Response from the service journey real-time query.
/// Contains updated estimated calls for all stops on the journey.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceJourneyRealtime {
    #[serde(default)]
    pub notices: Vec<Notice>,
    pub estimated_calls: Vec<IntermediateStop>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approach: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum TransportMode {
    Bus,
    Tram,
    Rail,
    Metro,
    Water,
    Air,
    Coach,
    Foot,
    Unknown,
}

impl std::fmt::Display for TransportMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Bus => write!(f, "🚌"),
            Self::Tram => write!(f, "🚊"),
            Self::Rail => write!(f, "🚆"),
            Self::Metro => write!(f, "🚇"),
            Self::Water => write!(f, "⛴️"),
            Self::Air => write!(f, "✈️"),
            Self::Coach => write!(f, "🚍"),
            Self::Foot => write!(f, "🚶"),
            Self::Unknown => write!(f, "🚏"),
        }
    }
}

pub mod london;
pub mod transit;

// --- Local storage wrapper ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimePeriod {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// Start of period as "HH:MM"
    pub start: String,
    /// End of period as "HH:MM"
    pub end: String,
}

impl TimePeriod {
    pub fn defaults() -> Vec<TimePeriod> {
        vec![
            TimePeriod {
                id: "morning".into(),
                name: "Morgen".into(),
                icon: "🌅".into(),
                start: "06:30".into(),
                end: "09:00".into(),
            },
            TimePeriod {
                id: "mid-morning".into(),
                name: "Formiddag".into(),
                icon: "☀️".into(),
                start: "09:00".into(),
                end: "11:30".into(),
            },
            TimePeriod {
                id: "lunch".into(),
                name: "Lunsj".into(),
                icon: "🍽️".into(),
                start: "11:30".into(),
                end: "13:00".into(),
            },
            TimePeriod {
                id: "afternoon".into(),
                name: "Ettermiddag".into(),
                icon: "🌤️".into(),
                start: "13:00".into(),
                end: "15:30".into(),
            },
            TimePeriod {
                id: "end-of-work".into(),
                name: "Fra jobb".into(),
                icon: "🏠".into(),
                start: "15:00".into(),
                end: "17:30".into(),
            },
            TimePeriod {
                id: "evening".into(),
                name: "Kveld".into(),
                icon: "🌙".into(),
                start: "18:00".into(),
                end: "22:00".into(),
            },
        ]
    }
}

pub const DEFAULT_MIN_TRANSFER_MINUTES: u32 = 5;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppData {
    pub version: u32,
    pub trip_types: Vec<TripType>,
    #[serde(default = "TimePeriod::defaults")]
    pub time_periods: Vec<TimePeriod>,
    #[serde(default = "default_min_transfer")]
    pub min_transfer_minutes: u32,
    /// Recently selected stops (most recent first, max 10)
    #[serde(default)]
    pub recent_stops: Vec<Stop>,
}

fn default_min_transfer() -> u32 {
    DEFAULT_MIN_TRANSFER_MINUTES
}

impl Default for AppData {
    fn default() -> Self {
        Self {
            version: 1,
            trip_types: Vec::new(),
            time_periods: TimePeriod::defaults(),
            min_transfer_minutes: DEFAULT_MIN_TRANSFER_MINUTES,
            recent_stops: Vec::new(),
        }
    }
}
