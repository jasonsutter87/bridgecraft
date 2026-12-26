//! Photos and videos by when they were taken, a heading for each day, in rows that fill the
//! width with every picture in its own shape. Nothing here draws or touches a file.
use crate::entry::{Entry, Kind};
use crate::facts::Facts;
use jiff::civil::{Date, DateTime};
use jiff::{tz::TimeZone, Timestamp};
use std::ops::Range;

pub fn belongs(kind: Kind) -> bool { kind.is_photo() || kind == Kind::Video }

/// When it was taken, and whether the picture says so itself. If not, it is the file's own date.
pub fn when(e: &Entry, f: Option<&Facts>) -> (DateTime, bool) {
    // Some cameras write zeros when their clock isn't set, which is no date at all.
    let said = f.and_then(|f| f.taken.as_deref()).and_then(|t| t.trim().parse::<DateTime>().ok()).filter(|t| t.year() > 0);
    if let Some(t) = said { return (t, true) }
    let file = e.modified.and_then(|t| Timestamp::try_from(t).ok()).unwrap_or(Timestamp::UNIX_EPOCH);
    (file.to_zoned_datetime(TimeZone::system()).datetime(), false)
}

pub fn today() -> Date { Timestamp::now().to_zoned_datetime(TimeZone::system()).date() }

/// "Today", "Yesterday" or "Saturday, 14 June 2025".
pub fn day_text(d: Date, today: Date) -> String {
    if d == today { "Today".into() } else if today.yesterday().is_ok_and(|y| y == d) { "Yesterday".into() } else { d.strftime("%A, %-d %B %Y").to_string() }
}
pub fn month_text(d: Date) -> String { d.strftime("%B %Y").to_string() }

/// Lengths are in points, and a shape is the width for a height of 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measures { pub wide: f32, pub high: f32, pub gap: f32, pub heading: f32 }

/// A line of the timeline: the heading of a day, or some of its pictures.
#[derive(Clone, Debug, PartialEq)]
pub struct Row { pub top: f32, pub high: f32, /** Which files. For a heading, all of its day. */ pub files: Range<usize>, /** The left edge and width of each picture. A heading has none. */ pub spans: Vec<(f32, f32)> }
impl Row { pub fn is_heading(&self) -> bool { self.spans.is_empty() } }

#[derive(Clone, Debug, Default)]
pub struct Rows { pub all: Vec<Row>, pub high: f32 }

/// Places files that are in order. `about` gives the day and the shape of each.
pub fn rows(count: usize, m: Measures, about: impl Fn(usize) -> (Date, f32)) -> Rows {
    // At least one picture goes in a row, also when a window has no room at all.
    let m = Measures { wide: m.wide.max(1.0), ..m };
    let (mut out, mut top, mut first) = (Rows::default(), 0.0, 0);
    while first < count {
        let day = about(first).0;
        let end = (first..count).find(|&i| about(i).0 != day).unwrap_or(count);
        out.all.push(Row { top, high: m.heading, files: first..end, spans: vec![] });
        top += m.heading;
        while first < end {
            // As many as fit at the wanted height, and then stretched to the full width.
            let (mut n, mut shapes) = (0, vec![]);
            let width = |shapes: &[f32], high: f32| shapes.iter().sum::<f32>() * high + m.gap * shapes.len().saturating_sub(1) as f32;
            while first + n < end && width(&shapes, m.high) < m.wide { shapes.push(shape(about(first + n).1)); n += 1 }
            let room = (m.wide - m.gap * (n - 1) as f32).max(1.0);
            // The last row of a day keeps the wanted height, and leaves the rest empty.
            let high = if width(&shapes, m.high) < m.wide { m.high } else { room / shapes.iter().sum::<f32>() };
            let mut x = 0.0;
            let spans = shapes.iter().map(|s| { let w = s * high; let at = x; x += w + m.gap; (at, w) }).collect();
            out.all.push(Row { top, high, files: first..first + n, spans });
            top += high + m.gap;
            first += n;
        }
    }
    out.high = top;
    out
}

/// A panorama or a long screenshot still leaves room for others.
fn shape(s: f32) -> f32 { if s.is_finite() { s.clamp(0.5, 3.0) } else { 1.0 } }

impl Rows {
    /// The rows that are between two heights.
    pub fn between(&self, from: f32, to: f32) -> Range<usize> {
        self.all.partition_point(|r| r.top + r.high < from)..self.all.partition_point(|r| r.top <= to)
    }
    /// The row of pictures that has this file.
    pub fn of(&self, file: usize) -> Option<usize> {
        let i = self.all.partition_point(|r| r.files.start <= file).checked_sub(1)?;
        (!self.all[i].is_heading() && self.all[i].files.contains(&file)).then_some(i)
    }
    /// The file above or below this one, the closest to its middle.
    pub fn beside(&self, file: usize, down: bool) -> Option<usize> {
        let at = self.of(file)?;
        let middle = |r: &Row, i: usize| r.spans[i].0 + r.spans[i].1 / 2.0;
        let from = middle(&self.all[at], file - self.all[at].files.start);
        let next = if down { self.all[at + 1..].iter().find(|r| !r.is_heading()) } else { self.all[..at].iter().rev().find(|r| !r.is_heading()) }?;
        (0..next.spans.len()).min_by(|&a, &b| (middle(next, a) - from).abs().total_cmp(&(middle(next, b) - from).abs())).map(|i| next.files.start + i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};
    fn day(n: i8) -> Date { Date::constant(2025, 6, n) }
    const M: Measures = Measures { wide: 1000.0, high: 200.0, gap: 10.0, heading: 40.0 };

    #[test]
    fn no_room_is_no_trouble() {
        for wide in [0.0, -50.0, f32::NAN, f32::NEG_INFINITY] {
            let r = rows(3, Measures { wide, high: 60.0, gap: 4.0, heading: 20.0 }, |_| (Date::constant(2025, 6, 1), 1.5));
            assert_eq!((r.all.len(), r.high.is_finite()), (4, true), "{wide}");
        }
    }

    #[test]
    fn rows_fill_the_width_and_keep_every_shape() {
        // 7 on one day and 2 on another.
        let shapes = [1.5, 0.75, 1.5, 1.0, 9.0, 1.5, 1.5, 1.5, f32::NAN];
        let r = rows(9, M, |i| (day(if i < 7 { 2 } else { 1 }), shapes[i]));
        assert_eq!(r.all.iter().filter(|r| r.is_heading()).map(|r| r.files.clone()).collect::<Vec<_>>(), [0..7, 7..9]);
        let pictures: Vec<_> = r.all.iter().filter(|r| !r.is_heading()).collect();
        assert_eq!(pictures.iter().flat_map(|r| r.files.clone()).collect::<Vec<_>>(), (0..9).collect::<Vec<_>>(), "each once, in order");
        for (n, r) in pictures.iter().enumerate() {
            let end = r.spans.last().map(|s| s.0 + s.1).unwrap();
            let is_last = r.files.end == 7 || r.files.end == 9;
            assert!(if is_last { end <= 1000.1 } else { (end - 1000.0).abs() < 0.1 }, "row {n} ends at {end}");
            assert!(r.high <= 200.1 && r.high > 80.0);
        }
        assert!(r.all.windows(2).all(|w| w[1].top >= w[0].top + w[0].high) && r.high >= r.all.last().unwrap().top);
        assert!(rows(0, M, |_| unreachable!()).all.is_empty());
        // One that is wider than the window.
        assert!(rows(1, Measures { wide: 90.0, ..M }, |_| (day(1), 3.0)).all[1].spans[0].1 <= 90.1);
    }

    #[test]
    fn up_and_down_go_to_the_nearest_picture() {
        let r = rows(12, M, |i| (day(if i < 10 { 2 } else { 1 }), 1.5));
        assert_eq!((r.beside(0, true), r.beside(0, false), r.beside(11, true)), (Some(4), None, None));
        assert_eq!((r.beside(5, false), r.beside(9, true), r.of(4), r.of(99)), (Some(1), Some(11), Some(2), None));
        assert_eq!(r.between(0.0, 10.0), 0..1);
        assert_eq!(r.between(-5.0, 1e9), 0..r.all.len());
    }

    #[test]
    fn the_date_taken_counts_and_else_the_files_own() {
        let mut e = crate::entry::load(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))).unwrap();
        e.modified = Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000));
        let said = |t: &str| when(&e, Some(&Facts { taken: Some(t.into()), ..Default::default() }));
        assert_eq!(said("2025-06-14 18:21:33"), (jiff::civil::date(2025, 6, 14).at(18, 21, 33, 0), true));
        for t in ["0000-00-00 00:00:00", "", "soon"] { assert!(!said(t).1 && said(t).0.year() == 2023, "{t}") }
        assert!(!when(&e, None).1);
        assert_eq!([day(14), day(13), day(12)].map(|d| day_text(d, day(14))), ["Today", "Yesterday", "Thursday, 12 June 2025"]);
    }
}
