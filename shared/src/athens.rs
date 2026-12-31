//! Keys stay outside the Entur and TfL namespaces, including saved links.
pub const STOP: &str = "ATH:Stop:";
pub const LINE: &str = "ATH:Line:";
pub const RUN: &str = "ATH:Run:";

/// Line numbers disambiguate neighbouring bays with the same name.
/// Keep this metadata out of saved stops, where it can go stale.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Suggestion {
    #[serde(flatten)]
    pub stop: crate::Stop,
    pub lines: Vec<String>,
}

pub fn in_area(p: crate::Position) -> bool {
    (37.5..=38.45).contains(&p.latitude) && (23.0..=24.25).contains(&p.longitude)
}
