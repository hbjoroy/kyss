use super::*;
use std::collections::HashMap;
#[derive(Deserialize)]
struct Row(String, String, f64, f64, Vec<String>, Vec<String>);
#[derive(Deserialize)]
struct Index {
    stops: Vec<Row>,
}

pub(super) struct Station {
    pub stop: Stop,
    key: String,
    aliases: String,
    lines: Vec<String>,
}
pub(super) type Stations = HashMap<String, Station>;

/// Accent-insensitive Greek and Latin search keys. Keep Greek names on
/// screen so a visitor can also recognise the station signs.
pub(super) fn latin(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        let token = match c {
            'α' | 'ά' => "a",
            'β' => "v",
            'γ' => "g",
            'δ' => "d",
            'ε' | 'έ' => "e",
            'ζ' => "z",
            'η' | 'ή' | 'ι' | 'ί' | 'ϊ' | 'ΐ' => "i",
            'θ' => "th",
            'κ' => "k",
            'λ' => "l",
            'μ' => "m",
            'ν' => "n",
            'ξ' => "x",
            'ο' | 'ό' | 'ω' | 'ώ' => "o",
            'π' => "p",
            'ρ' => "r",
            'σ' | 'ς' => "s",
            'τ' => "t",
            'υ' | 'ύ' | 'ϋ' | 'ΰ' => "y",
            'φ' => "f",
            'χ' => "ch",
            'ψ' => "ps",
            '\u{300}'..='\u{36f}' => "",
            _ if c.is_ascii_alphanumeric() => {
                out.push(c);
                continue;
            }
            _ => " ",
        };
        out.push_str(token);
    }
    out.replace("oy", "ou")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
fn common_name(s: &str) -> Option<&'static str> {
    match s {
        "syntagma" => Some("Syntagma"),
        "peiraias" | "pireas" | "peiraia" => Some("Piraeus"),
        "aerodromio" | "el venizelos" | "aerol athinon" => Some("Airport"),
        "akropoli" => Some("Acropolis"),
        "thiseio" => Some("Thissio"),
        "omonoia" => Some("Omonia"),
        "kifisia" => Some("Kifissia"),
        "st larisis" | "stathmos larisis" => Some("Larissa Station"),
        _ => None,
    }
}
pub(super) fn name(greek: &str, english: Option<&str>) -> String {
    let key = latin(greek);
    let translation = english
        .filter(|s| !s.is_empty())
        .or_else(|| common_name(&key));
    let Some(first) = key.get(..1) else {
        return greek.into();
    };
    let plain = format!("{}{}", first.to_ascii_uppercase(), &key[1..]);
    let en = translation.unwrap_or(&plain);
    if greek.is_ascii() || greek == en {
        greek.to_owned()
    } else {
        format!("{en} · {greek}")
    }
}
pub(super) fn heading(full: &str) -> String {
    let end = full.rsplit(" - ").next().unwrap_or(full).trim();
    name(end.strip_suffix(" (EXPRESS)").unwrap_or(end), None)
}

fn station(Row(id, label, lat, lon, modes, lines): Row) -> Option<(String, Station)> {
    if !valid(&id)
        || !athens::in_area(Position {
            latitude: lat,
            longitude: lon,
        })
    {
        return None;
    }
    let category = ["metro", "tram", "bus", "trolley"]
        .into_iter()
        .find(|mode| modes.iter().any(|m| m == mode))?;
    let key = latin(&label);
    let airport = id == "oasa:10705" || id == "stasy:ελ.-βενιζελοσ-metro";
    let display = name(&label, airport.then_some("Airport"));
    let mut aliases = latin(&display);
    if airport || key == "aerodromio" || key.starts_with("aerol athinon") {
        aliases.push_str(" airport flyplassen athens airport ath")
    }
    if key.contains("peiraia") {
        aliases.push_str(" piraeus pireus")
    }
    if key.contains("syntagma") {
        aliases.push_str(" sintagma")
    }
    if key.contains("akropoli") {
        aliases.push_str(" acropolis akropolis")
    }
    let stop = Stop {
        id: format!("{STOP}{id}"),
        name: display,
        lat,
        lon,
        quay_id: None,
        category: Some(category.into()),
    };
    let lines = lines
        .into_iter()
        .filter(|s| valid(s))
        .map(|s| code(&s))
        .collect();
    Some((
        id,
        Station {
            stop,
            key,
            aliases,
            lines,
        },
    ))
}
fn by_line(station: &Station, query: &str) -> bool {
    let matches_line = |q: &str| {
        station
            .lines
            .iter()
            .any(|line| line.eq_ignore_ascii_case(q))
    };
    matches_line(query)
        || query
            .split_once(' ')
            .is_some_and(|(line, name)| matches_line(line) && station.aliases.contains(name))
        || query
            .rsplit_once(' ')
            .is_some_and(|(name, line)| matches_line(line) && station.aliases.contains(name))
}

pub(super) fn matches(stations: &Stations, query: &str) -> Vec<athens::Suggestion> {
    let q = latin(query);
    if q.is_empty() {
        return vec![];
    }
    let mut hits = stations
        .values()
        .filter_map(|s| {
            let first = s
                .aliases
                .split_once(' ')
                .map_or(s.aliases.as_str(), |v| v.0);
            let grade = if s.key == q || first == q {
                0
            } else if s.key.starts_with(&q) || s.aliases.starts_with(&q) {
                1
            } else if s.aliases.contains(&q) {
                2
            } else if by_line(s, &q) {
                3
            } else {
                return None;
            };
            let mode = match s.stop.category.as_deref() {
                Some("metro") => 0,
                Some("tram") => 1,
                _ => 2,
            };
            Some(((grade, mode, s.key.len(), &s.stop.id), s))
        })
        .collect::<Vec<_>>();
    hits.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    hits.into_iter()
        .take(22)
        .map(|(_, s)| {
            let mut lines = s.lines.clone();
            lines.sort_by_key(|code| {
                !q.split_whitespace()
                    .any(|part| code.eq_ignore_ascii_case(part))
            });
            athens::Suggestion {
                stop: s.stop.clone(),
                lines,
            }
        })
        .collect()
}
impl Athens {
    pub(super) async fn stations(&self) -> Result<Arc<Stations>, StatusCode> {
        self.index
            .get((), async {
                let list: Index = self.get("stops", &[], 5000000).await?;
                let stops: Stations = list.stops.into_iter().filter_map(station).collect();
                (!stops.is_empty()).then_some(stops)
            })
            .await
            .ok_or(StatusCode::BAD_GATEWAY)
    }
}
#[cfg(test)]
pub(super) fn fixture(id: &str) -> (String, Station) {
    station(Row(
        id.into(),
        "Α".into(),
        37.98,
        23.73,
        vec!["bus".into()],
        vec![],
    ))
    .unwrap()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn line_search_selects_the_right_syntagma_bay() {
        let input = [("oasa:10341", "oasa:040"), ("oasa:10361", "oasa:Χ95")]
            .into_iter()
            .map(|(id, line)| {
                station(Row(
                    id.into(),
                    "ΣΥΝΤΑΓΜΑ".into(),
                    37.97,
                    23.73,
                    vec!["bus".into()],
                    vec![line.into()],
                ))
                .unwrap()
            })
            .collect();
        for q in ["X95", "Syntagma X95", "X95 Σύνταγμα"] {
            let hits = matches(&input, q);
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].stop.id, "ATH:Stop:oasa:10361");
            assert_eq!(hits[0].lines, ["X95"]);
        }
    }
    #[test]
    fn greek_signs_and_visitor_spellings() {
        let mut input = Stations::new();
        for (id, n) in [
            ("stasy:συνταγμα-metro", "Σύνταγμα"),
            ("stasy:αερ-metro", "Αεροδρόμιο"),
            ("oasa:14", "ΠΕΙΡΑΙΑΣ"),
            ("oasa:15", "ΑΕΡΟΔΡΟΜΙΟΥ"),
        ] {
            let (k, s) = station(Row(
                id.into(),
                n.into(),
                37.98,
                23.73,
                vec!["metro".into()],
                vec![],
            ))
            .unwrap();
            input.insert(k, s);
        }
        for q in ["Syntagma", "sintagma", "ΣΥΝΤΑΓΜΑ", "Σύνταγμα"] {
            assert_eq!(matches(&input, q)[0].stop.name, "Syntagma · Σύνταγμα");
        }
        for q in ["Airport", "flyplassen", "Piraeus", "Πειραιάς"] {
            assert_eq!(matches(&input, q).len(), 1);
        }
        assert!(matches(&input, "..").is_empty());
        assert_eq!(
            heading("ΣΥΝΤΑΓΜΑ - ΑΕΡΟΛ. ΑΘΗΝΩΝ (EXPRESS)"),
            "Airport · ΑΕΡΟΛ. ΑΘΗΝΩΝ"
        );
    }
}
