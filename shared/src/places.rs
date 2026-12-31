//! A location chosen by name is a fixed endpoint, never a live device fix.
use crate::{Position, Stop};
use serde::{Deserialize, Serialize};

pub const LONDON: &str = "TFL:Place:";
pub const NORWAY: &str = "NO:Place:";

pub fn is_place(id: &str) -> bool {
    id.starts_with(LONDON) || id.starts_with(NORWAY) || id.starts_with(crate::london::ADDRESS)
}

pub fn point(id: &str) -> Option<Position> {
    let coordinates = id
        .strip_prefix(LONDON)
        .or_else(|| id.strip_prefix(NORWAY))?;
    let (lat, lon) = coordinates.split_once(',')?;
    let p = Position {
        latitude: lat.parse().ok()?,
        longitude: lon.parse().ok()?,
    };
    p.in_area(id.starts_with(LONDON)).then_some(p)
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Nearby {
    pub stop: Stop,
    pub metres: u32,
    pub lines: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_points_stay_in_their_region() {
        assert!(point("TFL:Place:51.5,-0.13").is_some());
        assert!(point("NO:Place:58.145,7.995").is_some());
        for invalid in [
            "TFL:Place:58,8",
            "NO:Place:51.4,-0.2",
            "NO:Place:NaN,5",
            "TFL:Place:51.3,-0.1/abc",
            "ATH:Place:58,8",
        ] {
            assert!(point(invalid).is_none());
        }
    }
}
