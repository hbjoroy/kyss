//! Infer one likely bus interval from live predictions, never from a timetable.
//! Keep it separate from reported positions, including in the wire format.
use super::journey::encode;
use crate::traffic::geometry::{Point, decode};
use chrono::DateTime;
use kyss_shared::london::{Arrival, Estimate, LondonLine, Route, Section};

fn metres(a: Point, b: Point) -> f64 {
    // Short distances in Greater London.
    ((b[0] - a[0]) * 69_300.).hypot((b[1] - a[1]) * 111_200.)
}

fn eta(a: &Arrival) -> Option<i64> {
    Some(
        DateTime::parse_from_rfc3339(&a.expected)
            .ok()?
            .timestamp_millis(),
    )
}

// Require an unambiguous branch and a predecessor. When the next prediction
// is at the terminus we cannot know whether the bus has even left the depot.
fn branch<'a>(routes: &'a [Route], calls: &[Arrival]) -> Option<(&'a Route, usize)> {
    let first = calls.first()?;
    let second = calls.get(1)?;
    let mut matches = routes.iter().flat_map(|r| {
        r.stops
            .windows(2)
            .enumerate()
            .filter(move |(_, p)| p[0].id == first.stop && p[1].id == second.stop)
            .map(move |(i, _)| (r, i))
    });
    let (r, i) = matches.next()?;
    (i > 0 && matches.next().is_none()).then_some((r, i))
}

// Locate each stop on the actual line, including curves between sparse points.
// Reject ambiguous crossings where distinct parts of the shape are equally close.
fn locate(path: &[Point], offsets: &[f64], point: Point) -> Option<usize> {
    let (at, d) = path
        .iter()
        .enumerate()
        .map(|(i, p)| (i, metres(*p, point)))
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    if d > 45.
        || path
            .iter()
            .enumerate()
            .any(|(i, p)| (offsets[i] - offsets[at]).abs() > 100. && metres(*p, point) < d + 8.)
    {
        return None;
    }
    Some(at)
}

pub(super) fn forecast(
    line: &LondonLine,
    calls: &[Arrival],
    generated: i64,
    ttl: Option<i64>,
    now: i64,
) -> Option<Estimate> {
    let (route, next) = branch(&line.routes, calls)?;
    let arrival = eta(&calls[0])?;
    let expires = (generated + 90_000)
        .min(arrival + 10_000)
        .min(ttl.unwrap_or(i64::MAX));
    if generated > now + 5_000 || expires <= now || !(0..=240_000).contains(&(arrival - now)) {
        return None;
    }
    let path = decode(route.path.as_deref()?)?;
    let mut offsets = vec![0.0];
    for pair in path.windows(2) {
        offsets.push(offsets.last()? + metres(pair[0], pair[1]));
    }
    let previous = &route.stops[next - 1];
    let mut start = locate(&path, &offsets, previous.point)?;
    let mut sections = vec![];
    let mut speeds = vec![];
    let mut length = 0.;
    for (i, (stop, call)) in route.stops[next..].iter().zip(calls).take(16).enumerate() {
        if stop.id != call.stop {
            break;
        }
        let Some(end) = locate(&path, &offsets, stop.point) else {
            break;
        };
        let distance = offsets[end] - offsets[start];
        if !(25.0..=1800.0).contains(&distance) {
            break;
        }
        if i == 0 {
            length = distance;
        } else if i <= 5 {
            let interval = eta(call)? - eta(&calls[i - 1])?;
            if (20_000..=300_000).contains(&interval) {
                let speed = distance * 1000. / interval as f64;
                if (0.8..=15.0).contains(&speed) {
                    speeds.push(speed);
                }
            }
        }
        sections.push(Section {
            to: stop.id.clone(),
            path: encode(path[start..=end].iter().copied())?,
        });
        start = end;
    }
    // Median includes dwell time and resists an unusually fast or delayed stop.
    speeds.sort_by(f64::total_cmp);
    let hi = *speeds.get(speeds.len() / 2)?;
    let lo = speeds[(speeds.len() - 1) / 2];
    let duration = (length * 1000. / ((lo + hi) * 0.5)).round() as i64;
    if arrival - now > duration * 2 + 45_000 {
        return None;
    }
    Some(Estimate {
        generated_ms: generated,
        expires_ms: expires,
        arrival_ms: arrival,
        travel_ms: duration.clamp(20_000, 300_000).max(arrival - generated),
        previous: previous.name.clone(),
        next: calls[0].name.clone(),
        sections,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use kyss_shared::transit::Place;
    fn fixture() -> (LondonLine, Vec<Arrival>) {
        let points = [
            [0., 51.5],
            [0.001, 51.501],
            [0.003, 51.5],
            [0.006, 51.5],
            [0.009, 51.5],
        ];
        let stops = [0, 2, 3, 4].map(|n| Place {
            id: format!("s{n}"),
            name: n.to_string(),
            point: points[n],
        });
        let calls = stops[1..]
            .iter()
            .enumerate()
            .map(|(i, s)| Arrival {
                stop: s.id.clone(),
                name: s.name.clone(),
                line: "a".into(),
                code: "1".into(),
                platform: String::new(),
                vehicle: None,
                location: String::new(),
                towards: String::new(),
                expected: format!("1970-01-01T00:0{i}:50Z"),
            })
            .collect();
        let route = Route {
            name: String::new(),
            path: encode(points.into_iter()),
            stops: stops.to_vec(),
        };
        (
            LondonLine {
                code: "1".into(),
                routes: vec![route],
            },
            calls,
        )
    }

    #[test]
    fn follows_shape_and_expires_even_when_cached() {
        let (line, calls) = fixture();
        let e = forecast(&line, &calls, 0, Some(55_000), 10_000).unwrap();
        assert_eq!(e.expires_ms, 55_000);
        assert_eq!(e.sections.len(), 3);
        assert_eq!(decode(&e.sections[0].path).unwrap()[1], [0.001, 51.501]);
        assert!(forecast(&line, &calls, 0, Some(5_000), 10_000).is_none());
        assert!(forecast(&line, &calls, -85_000, None, 10_000).is_none());
    }
    #[test]
    fn no_guess_at_origin_or_ambiguous_or_missing_route() {
        let (mut line, calls) = fixture();
        let empty = |line: &LondonLine| forecast(line, &calls, 0, None, 10_000).is_none();
        line.routes.push(line.routes[0].clone());
        assert!(empty(&line));
        line.routes.pop();
        line.routes[0].stops.remove(0);
        assert!(empty(&line));
        assert!(empty(&LondonLine {
            code: String::new(),
            routes: vec![]
        }));
    }
}
