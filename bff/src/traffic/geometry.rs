//! Local metre approximation for short distances to a bus shape, never used for routing.
pub type Point = [f64; 2];

/// Shared five-decimal polyline format, accepting GeoJSON [longitude, latitude].
pub(crate) fn encode(points: impl Iterator<Item = [f64; 2]>) -> Option<String> {
    let mut previous = [0i32; 2];
    let mut out = String::new();
    let mut count = 0;
    for [lon, lat] in points {
        if lon.abs() > 180. || lat.abs() > 85. || count >= 12000 {
            return None;
        }
        for (v, prev) in [lat, lon].iter().zip(&mut previous) {
            let scaled = (v * 100000.).round() as i32;
            let delta = scaled - *prev;
            *prev = scaled;
            let mut u = ((delta << 1) ^ (delta >> 31)) as u32;
            while u >= 32 {
                out.push(((u & 31) as u8 + 95) as char);
                u >>= 5
            }
            out.push((u as u8 + 63) as char);
        }
        count += 1;
    }
    (count >= 2).then_some(out)
}

pub fn decode(encoded: &str) -> Option<Vec<Point>> {
    fn delta(bytes: &mut std::str::Bytes<'_>) -> Option<i32> {
        let mut value = 0_i32;
        for shift in (0..30).step_by(5) {
            let part = bytes.next()?.checked_sub(63)?;
            if part > 63 {
                return None;
            }
            value |= i32::from(part & 31) << shift;
            if part < 32 {
                return Some((value >> 1) ^ -(value & 1));
            }
        }
        None
    }
    let mut bytes = encoded.bytes();
    let (mut lat, mut lon) = (0_i32, 0_i32);
    let mut path = Vec::new();
    while bytes.len() != 0 {
        lat = lat.checked_add(delta(&mut bytes)?)?;
        lon = lon.checked_add(delta(&mut bytes)?)?;
        if lat.unsigned_abs() > 9_000_000 || lon.unsigned_abs() > 18_000_000 || path.len() >= 12000
        {
            return None;
        }
        path.push([f64::from(lon) / 1e5, f64::from(lat) / 1e5]);
    }
    (path.len() >= 2).then_some(path)
}

fn distance2([x, y]: Point, [a, b]: Point, [c, d]: Point) -> f64 {
    let (u, v) = (c - a, d - b);
    let t = (((x - a) * u + (y - b) * v) / (u * u + v * v).max(1e-10)).clamp(0., 1.);
    (a + t * u - x).powi(2) + (b + t * v - y).powi(2)
}

fn side(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

pub fn near(route: &[Point], road: &[Point], budget: &mut usize) -> bool {
    const LIMIT: f64 = 35. * 35.;
    let Some(origin) = route.first() else {
        return false;
    };
    let scale = 111_320. * origin[1].to_radians().cos();
    let xy = |p: Point| [(p[0] - origin[0]) * scale, (p[1] - origin[1]) * 111_320.];
    let mut lower = [f64::INFINITY; 2];
    let mut upper = [f64::NEG_INFINITY; 2];
    for point in route {
        let p = xy(*point);
        for k in 0..2 {
            lower[k] = lower[k].min(p[k] - 35.);
            upper[k] = upper[k].max(p[k] + 35.);
        }
    }
    for (i, p) in road.iter().enumerate() {
        let u = xy(*p);
        let v = xy(*road.get(i + 1).unwrap_or(p));
        if (0..2).any(|k| u[k].min(v[k]) > upper[k] || u[k].max(v[k]) < lower[k]) {
            continue;
        }
        for pair in route.windows(2) {
            if *budget == 0 {
                return false;
            }
            *budget -= 1;
            let (a, b) = (xy(pair[0]), xy(pair[1]));
            if (0..2).any(|k| {
                a[k].max(b[k]) + 35. < u[k].min(v[k]) || u[k].max(v[k]) + 35. < a[k].min(b[k])
            }) {
                continue;
            }
            if distance2(u, a, b) <= LIMIT
                || distance2(v, a, b) <= LIMIT
                || distance2(a, u, v) <= LIMIT
                || distance2(b, u, v) <= LIMIT
                || (side(a, b, u) * side(a, b, v) < 0. && side(u, v, a) * side(u, v, b) < 0.)
            {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_shape_and_invalid_input() {
        let coords = decode("_p~iF~ps|U_ulLnnqC_mqNvxq`@").unwrap();
        assert_eq!(coords[1], [-120.95, 40.7]);
        for bad in ["", "??", "!!!!", "~~", "_p~iF~ps|U_"] {
            assert!(decode(bad).is_none())
        }
    }

    #[test]
    fn point_or_line_must_be_near_route_not_merely_inside_tile() {
        let route = [[5.1, 60.3], [5.11, 60.3]];
        let mut budget = 50;
        assert!(near(&route, &[[5.105, 60.3002]], &mut budget));
        assert!(!near(&route, &[[5.105, 60.301]], &mut budget));
        assert!(near(&route, &[[5.105, 60.29], [5.105, 60.31]], &mut budget));
        assert!(!near(&route, &[[5.105, 60.29], [5.105, 60.31]], &mut 0));
    }
}
