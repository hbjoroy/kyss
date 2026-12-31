//! TfL accepts British postcodes and street names followed by a house number.
//! Suggest the input as a search, never as a verified stop or a live board.
use kyss_shared::{Stop, london::ADDRESS};

fn postcode(s: &str) -> bool {
    if !(5..=7).contains(&s.len()) || !s.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    let (outer, inner) = s.split_at(s.len() - 3);
    let letters = outer.bytes().take_while(u8::is_ascii_alphabetic).count();
    (1..=2).contains(&letters)
        && outer
            .as_bytes()
            .get(letters)
            .is_some_and(u8::is_ascii_digit)
        && outer.len() <= letters + 2
        && inner.as_bytes()[0].is_ascii_digit()
        && inner[1..].bytes().all(|c| c.is_ascii_alphabetic())
}

pub(super) fn house(s: &str) -> bool {
    let digits = s
        .strip_suffix(|c: char| c.is_ascii_alphabetic())
        .unwrap_or(s);
    (1..=5).contains(&digits.len()) && digits.bytes().all(|c| c.is_ascii_digit())
}

pub(super) fn resolve(s: &str) -> Option<String> {
    if s.len() > 90
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" -'".contains(&b))
    {
        return None;
    }
    let compact = s.replace(' ', "");
    if postcode(&compact) {
        return Some(compact.to_ascii_uppercase());
    }
    let words = s.split_whitespace().collect::<Vec<_>>();
    let (street, number) = match words.as_slice() {
        [n, rest @ ..] if house(n) => (rest, n),
        [rest @ .., n] if house(n) => (rest, n),
        _ => return None,
    };
    let suffix = street.last()?.to_ascii_lowercase();
    if street.len() < 2
        || !matches!(
            suffix.as_str(),
            "road"
                | "rd"
                | "street"
                | "st"
                | "lane"
                | "ln"
                | "avenue"
                | "ave"
                | "square"
                | "sq"
                | "place"
                | "pl"
                | "way"
                | "court"
                | "crescent"
                | "drive"
                | "walk"
                | "park"
                | "grove"
                | "terrace"
                | "gardens"
                | "hill"
                | "mews"
                | "row"
                | "close"
                | "broadway"
                | "green"
        )
    {
        return None;
    }
    Some(format!("{} {number}", street.join(" ")))
}

pub(super) fn suggest(q: &str) -> Option<Stop> {
    let target = resolve(q)?;
    let post = postcode(&target);
    Some(Stop {
        id: format!("{ADDRESS}{target}"),
        name: if post {
            format!(
                "{} {}",
                &target[..target.len() - 3],
                &target[target.len() - 3..]
            )
        } else {
            q.to_owned()
        },
        category: Some(if post { "postcode" } else { "address" }.into()),
        // No point is known until TfL has resolved the journey endpoints.
        lat: 0.,
        lon: 0.,
        quay_id: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_work_in_both_orders_without_shadowing_stations() {
        assert_eq!(resolve("221B Baker Street"), resolve("Baker Street 221B"));
        assert_eq!(resolve("Baker Rd 42").as_deref(), Some("Baker Rd 42"));
        assert_eq!(resolve("nw1 6XE").as_deref(), Some("NW16XE"));
        for invalid in [
            "Heathrow Terminal 5",
            "Baker Street",
            "King's Cross",
            "TFL:Stop:1",
            "../x?mode=bus",
            "12 / Road",
            "W1 2",
        ] {
            assert!(resolve(invalid).is_none());
        }
    }
}
