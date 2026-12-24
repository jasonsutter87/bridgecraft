//! Where on Earth something is, as cameras write it (Exif 2.32, section 4.6.6)
//! and as XMP does (ISO 16684-1 and the Exif schema for it).

/// Degrees north and east. South and west are below zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot { pub lat: f64, pub lon: f64 }

impl Spot {
    /// Nothing when it can't be a real place. Exactly 0, 0 is what devices write
    /// when they don't know, and lies in the open sea.
    pub fn new(lat: f64, lon: f64) -> Option<Spot> {
        let real = lat.abs() <= 90.0 && lon.abs() <= 180.0 && (lat, lon) != (0.0, 0.0);
        real.then_some(Spot { lat, lon })
    }

    /// The distance over the ground, in kilometres.
    pub fn km_to(self, other: Spot) -> f64 {
        const EARTH: f64 = 6371.0;
        let half = |a: f64, b: f64| ((a - b).to_radians() / 2.0).sin().powi(2);
        let h = half(self.lat, other.lat) + self.lat.to_radians().cos() * other.lat.to_radians().cos() * half(self.lon, other.lon);
        2.0 * EARTH * h.clamp(0.0, 1.0).sqrt().asin()
    }
}

/// Which letters a direction can have, the one above zero first, and the most degrees.
pub const LATITUDE: ([char; 2], f64) = (['N', 'S'], 90.0);
pub const LONGITUDE: ([char; 2], f64) = (['E', 'W'], 180.0);

/// Degrees, minutes and seconds, of which the last ones may be left out, and the
/// letter of the direction. Without a letter there is no telling which side it is.
pub fn degrees(parts: &[f64], letter: char, (letters, most): ([char; 2], f64)) -> Option<f64> {
    let (Some(d), true) = (parts.first(), parts.len() <= 3) else { return None };
    // Rounding makes some cameras write 60 seconds.
    if !(0.0..=most).contains(d) || parts[1..].iter().any(|p| !(0.0..=60.0).contains(p)) { return None }
    let all = parts.iter().rev().fold(0.0, |sum, p| sum / 60.0 + p);
    let at = letters.iter().position(|l| *l == letter.to_ascii_uppercase())?;
    Some(if at == 0 { all } else { -all })
}

/// "59,54.8N" or "10,45,6E", as XMP writes them.
pub fn from_text(lat: &str, lon: &str) -> Option<Spot> {
    let one = |s: &str, direction| {
        let s = s.trim();
        let letter = s.chars().last().filter(char::is_ascii)?;
        let parts = s[..s.len() - 1].split(',').map(|p| p.trim().parse::<f64>().ok()).collect::<Option<Vec<_>>>()?;
        degrees(&parts, letter, direction)
    };
    Spot::new(one(lat, LATITUDE)?, one(lon, LONGITUDE)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: Option<Spot>, lat: f64, lon: f64) -> bool { a.is_some_and(|a| (a.lat - lat).abs() < 1e-6 && (a.lon - lon).abs() < 1e-6) }

    #[test]
    fn text_from_xmp() {
        assert!(near(from_text("12,30N", "45,15E"), 12.5, 45.25));
        assert!(near(from_text("12,30.6S", "45,15,36W"), -12.51, -45.26));
        assert!(near(from_text(" 12.5s ", "0W"), -12.5, 0.0));
        for (lat, lon) in [("", ""), ("N", "E"), ("12,30", "45,15"), ("12,30E", "45,15N"), ("91,0N", "1,0E"), ("12,61N", "1,0E"), ("89,60,60N", "180,1E"), ("-1,0N", "1,0E"),
            ("nanN", "1,0E"), ("infN", "1,0E"), ("1,2,3,4N", "1,0E"), ("0,0N", "0,0E"), ("12,30é", "1,0E"), ("1,,2N", "1,0E")] {
            assert_eq!(from_text(lat, lon), None, "{lat} {lon}");
        }
    }
    #[test]
    fn impossible_places_are_none() {
        for (lat, lon) in [(0.0, 0.0), (-0.0, 0.0), (90.1, 0.0), (0.0, -180.1), (f64::NAN, 1.0), (1.0, f64::INFINITY)] { assert_eq!(Spot::new(lat, lon), None) }
        assert!(Spot::new(0.0, 12.0).is_some() && Spot::new(-90.0, 180.0).is_some());
    }
    #[test]
    fn distances() {
        let at = |lat, lon| Spot { lat, lon };
        assert!((at(0.0, 179.5).km_to(at(0.0, -179.5)) - 111.2).abs() < 0.1, "across the date line");
        assert!((at(90.0, 0.0).km_to(at(-90.0, 0.0)) - 20015.0).abs() < 1.0);
    }
}
