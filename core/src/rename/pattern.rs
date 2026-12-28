//! What a new name is made of: the text someone types, with pieces such as `{name}` or `{date}`.
use crate::facts::{self, named, Facts};
use crate::words::t;
use crate::{meta, tr};
use std::path::Path;

/// What a photo says about itself, as far as a name can have it.
#[derive(Clone, Debug, Default)]
pub struct Details { taken: Option<Taken>, camera: String, lens: String, iso: String, title: String, creator: String, rating: i8 }

impl Details {
    pub fn of(f: &Facts, rating: i8) -> Details {
        let said = |list, name| named(list, name).map(tame).unwrap_or_default();
        Details {
            taken: f.taken.as_deref().and_then(Taken::read), rating,
            camera: said(&f.camera, "Camera"), lens: said(&f.camera, "Lens"), iso: said(&f.camera, "ISO"),
            title: said(&f.credits, "Title"), creator: said(&f.credits, "Creator"),
        }
    }
    /// From the file itself, but never where it was taken.
    pub fn read(path: &Path) -> Details { Details::of(&facts::read_without_place(path), meta::read(path).map_or(0, |t| t.rating)) }
}

/// Photos come from anyone, and what they say can hold anything. Signs that a name can't have, or that
/// would make it look like another one because they can't be seen, become "_". A dot too, so that nothing gets an ending this way.
fn tame(said: &str) -> String {
    const LONGEST: usize = 60;
    let ok = |c: char| !(c.is_control() || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}' | '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*' | '.'));
    let all: Vec<char> = said.trim().chars().take(LONGEST).collect();
    let near = |i: usize, by: isize| i.checked_add_signed(by).and_then(|i| all.get(i)).copied();
    all.iter().enumerate().map(|(i, &c)| if c.is_whitespace() && !c.is_control() { ' ' } else if ok(c) || belongs(near(i, -1), c, near(i, 1)) { c } else { '_' }).collect::<String>().trim_end().into()
}

/// Whether a sign that can't be seen is part of how its neighbors look: in emoji, and between letters of Arabic and Indic scripts.
fn belongs(before: Option<char>, c: char, after: Option<char>) -> bool {
    let emoji = |c: Option<char>| c.is_some_and(|c| matches!(c, '\u{203c}'..='\u{3299}' | '\u{fe0f}' | '\u{1f000}'..='\u{1faff}') && !c.is_alphabetic() && c != '\u{2800}' && !c.is_whitespace());
    let joins = |c: Option<char>| c.is_some_and(|c| matches!(c, '\u{600}'..='\u{dff}') && !c.is_control());
    match c {
        '\u{fe0f}' => before != Some(c) && emoji(before),
        '\u{200c}' | '\u{200d}' => c == '\u{200d}' && emoji(before) && emoji(after) || joins(before) && joins(after),
        _ => false,
    }
}

/// Year, month, day, hour, minute and second.
#[derive(Clone, Copy, Debug)]
struct Taken([u32; 6]);

impl Taken {
    /// "2026:12:28 09:05:07", or with other signs between the numbers. The time may be missing.
    fn read(said: &str) -> Option<Taken> {
        let mut all = [0; 6];
        let mut numbers = said.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty());
        for (i, slot) in all.iter_mut().enumerate() {
            match numbers.next() { Some(n) => *slot = n.parse().ok()?, None if i >= 3 => break, None => return None }
        }
        // Cameras whose clock was never set say 0000:00:00.
        let [year, month, day, ..] = all;
        ((1..=9999).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day)).then_some(Taken(all))
    }
    /// `%Y %y %m %d %H %M %S`, as in many other programs. Everything else stays as it is.
    fn write(&self, how: &str) -> String {
        let [year, month, day, hour, minute, second] = self.0;
        let (mut out, mut rest) = (String::new(), how.chars());
        while let Some(c) = rest.next() {
            if c != '%' { out.push(c); continue }
            let two = match rest.next() {
                Some('Y') => { out += &format!("{year:04}"); continue }
                Some('y') => year % 100, Some('m') => month, Some('d') => day, Some('H') => hour, Some('M') => minute, Some('S') => second,
                other => { out.push('%'); out.extend(other); continue }
            };
            out += &format!("{two:02}");
        }
        out
    }
}

/// Whether a name made this way needs more than the file's place. Reading that takes a while.
pub fn needs_details(pattern: &str) -> bool {
    pattern.split('{').skip(1).filter_map(|p| p.split_once('}')).any(|(token, _)| token.starts_with("date:") || matches!(token, "date" | "camera" | "lens" | "iso" | "rating" | "title" | "creator"))
}

/// The new name of a file, without its ending. An empty pattern keeps the name.
pub(super) fn expand(pattern: &str, from: &Path, n: usize, about: &Details) -> Result<String, String> {
    const DAY: &str = "%Y%m%d";
    let stem = from.file_stem().and_then(|s| s.to_str()).ok_or(t("a file name is not readable text"))?;
    if pattern.trim().is_empty() { return Ok(stem.into()) }
    let taken = |how| about.taken.map(|t| t.write(how)).unwrap_or_default();
    let (mut out, mut rest) = (String::new(), pattern);
    while let Some(open) = rest.find('{') {
        out += &rest[..open];
        let close = rest[open..].find('}').ok_or(t("an opening brace has no closing one"))? + open;
        out += &match &rest[open + 1..close] {
            "name" => stem.into(),
            "n" | "seq" => n.to_string(),
            "num" => stem[stem.trim_end_matches(|c: char| c.is_ascii_digit()).len()..].into(),
            "folder" => from.parent().and_then(Path::file_name).map(|f| f.to_string_lossy().into_owned()).unwrap_or_default(),
            "ext" => from.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default(),
            "camera" => about.camera.clone(), "lens" => about.lens.clone(), "iso" => about.iso.clone(),
            "title" => about.title.clone(), "creator" => about.creator.clone(), "rating" => about.rating.to_string(),
            "date" => taken(DAY),
            token => match token.strip_prefix("date:") { Some(how) => taken(how), None => padded(token, n)? },
        };
        rest = &rest[close + 1..];
    }
    Ok(out + rest)
}

/// `{n:4}` or `{seq:4}`.
fn padded(token: &str, n: usize) -> Result<String, String> {
    const WIDEST: usize = 12;
    let width = token.strip_prefix("n:").or_else(|| token.strip_prefix("seq:")).and_then(|w| w.parse::<usize>().ok()).filter(|w| *w <= WIDEST);
    let width = width.ok_or_else(|| tr!("unknown token {token}", token = format_args!("{{{token}}}")))?;
    Ok(format!("{n:0width$}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(taken: &str, title: &str) -> Details {
        let camera = vec![("Camera", "FUJIFILM X-T5".into()), ("Lens", "XF 35mm F1.4 R".into()), ("ISO", "400".into())];
        Details::of(&Facts { taken: Some(taken.into()), camera, credits: vec![("Title", title.into()), ("Creator", "Ada".into())], ..Facts::default() }, 4)
    }
    fn name(pattern: &str, about: &Details) -> String { expand(pattern, Path::new("trip/IMG_0042.NEF"), 7, about).unwrap() }

    #[test]
    fn each_piece_has_its_value() {
        let a = about("2026:12:28 09:05:07", "Rome");
        for (pattern, wanted) in [
            ("{folder}_{num}_{name}_{ext}", "trip_0042_IMG_0042_NEF"), ("{n}-{seq}-{n:3}-{seq:3}", "7-7-007-007"),
            ("{date}", "20261228"), ("{date:%y%m%d_%H%M%S}", "261228_090507"), ("{date:%Y %q%}", "2026 %q%"),
            ("{camera}, {lens}", "FUJIFILM X-T5, XF 35mm F1_4 R"), ("{iso} {rating} {title} {creator}", "400 4 Rome Ada"), (" ", "IMG_0042"),
        ] { assert_eq!(name(pattern, &a), wanted, "{pattern}") }
        assert_eq!(name("a{date}{camera}{title}", &Details::default()), "a", "what a file doesn't say is left out");
        for wrong in ["{nope}", "{n:13}", "{n", "{date"] { assert!(expand(wrong, Path::new("a.png"), 1, &a).is_err(), "{wrong}") }
    }

    #[test]
    fn a_date_that_cannot_be_is_no_date() {
        for none in ["", "0000:00:00 00:00:00", "2026", "2026:13:01", "99999999999999:01:01", "soon"] { assert_eq!(name("{date}", &about(none, "")), "", "{none}") }
        assert_eq!(name("{date:%Y-%m-%d %H%M}", &about("2026-01-02", "")), "2026-01-02 0000");
    }

    #[test]
    fn what_a_photo_says_cant_break_out_of_the_name() {
        for (title, wanted) in [("../../etc/passwd", "______etc_passwd"), ("a:b*c?", "a_b_c_"), ("run.command", "run_command"), ("gpj\u{202e}exe", "gpj_exe"), ("a\nb\0", "a_b_"), ("a\u{2003}b\u{3000}c", "a b c"), ("Invoice\u{3164}", "Invoice_"), ("\u{2800}", "_"), ("\u{2764}\u{fe0f}", "\u{2764}\u{fe0f}"), ("\u{2764}\u{fe0f}\u{fe0f}", "\u{2764}\u{fe0f}_"), ("A\u{fe0f}\u{200d}", "A__"), ("\u{645}\u{6cc}\u{200c}\u{62e}", "\u{645}\u{6cc}\u{200c}\u{62e}"), ("\u{645}\u{200c}", "\u{645}_"), ("\u{1f469}\u{200d}\u{1f467}", "\u{1f469}\u{200d}\u{1f467}"), (" x ", "x")] {
            assert_eq!(name("{title}", &about("", title)), wanted, "{title:?}");
        }
        assert_eq!(name("{title}", &about("", &"x".repeat(500))).len(), 60);
        assert_eq!(name("{title}", &about("", "{name}{n}")), "{name}{n}", "it isn't a pattern itself");
    }

    #[test]
    fn only_some_pieces_need_the_file_to_be_read() {
        for no in ["", "{name}_{n:3}", "{folder}{num}{ext}", "date", "{date"] { assert!(!needs_details(no), "{no}") }
        for yes in ["{date}", "x{date:%Y}", "{n}{title}", "{rating}"] { assert!(needs_details(yes), "{yes}") }
    }
}
