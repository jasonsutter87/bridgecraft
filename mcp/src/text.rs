//! Text that came from a file, made safe to show. Whoever made the file chose
//! it, so it may be long, invisible, or written to mislead.

use serde_json::Value;
use std::path::PathBuf;

const LONGEST: usize = 2_000;
const CUT: &str = " [cut]";

/// Without characters that hide or reorder text, and not too long.
pub fn clean(s: &str) -> String {
    let mut out: String = s.chars().filter_map(|c| if matches!(c, '\n' | '\r' | '\t' | '\u{2028}' | '\u{2029}') { Some(' ') } else { (!unseen(c)).then_some(c) }).take(LONGEST + 1).collect();
    if out.chars().count() > LONGEST {
        out = out.chars().take(LONGEST).collect();
        out.push_str(CUT);
    }
    out
}

/// A reply as the assistant gets it. What is only for reading was cleaned before;
/// what is left are paths, which must still work when they come back. So what
/// can't be seen is spelled out, like `\u{202e}`, and `path` turns it back.
pub fn show(v: &mut Value) {
    match v {
        Value::String(s) => if s.contains(|c| c == '\\' || hides(c)) { *s = spell_out(s) },
        Value::Array(all) => all.iter_mut().for_each(show),
        Value::Object(all) => all.values_mut().for_each(show),
        _ => {}
    }
}

/// The path an assistant means, given as `show` shows it or as it is.
pub fn path(asked: &str) -> PathBuf {
    let (mut out, mut rest) = (String::new(), asked);
    while let Some(at) = rest.find('\\') {
        out += &rest[..at];
        match spelled(&rest[at..]) {
            Some((c, len)) => { out.push(c); rest = &rest[at + len..] }
            None => { out.push('\\'); rest = &rest[at + 1..] }
        }
    }
    (out + rest).into()
}

/// A backslash is spelled out only where it would be taken for the start of this.
pub fn spell_out(s: &str) -> String {
    s.char_indices().map(|(at, c)| if hides(c) || spelled(&s[at..]).is_some() { format!("\\u{{{:x}}}", c as u32) } else { c.into() }).collect()
}

/// The character spelled out at the start of `s`, and how much of `s` that takes.
fn spelled(s: &str) -> Option<(char, usize)> {
    const LONGEST: usize = 6;
    let rest = s.strip_prefix("\\u{")?;
    let len = rest.bytes().take(LONGEST + 1).position(|b| b == b'}')?;
    let digits = &rest[..len];
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) { return None }
    Some((char::from_u32(u32::from_str_radix(digits, 16).ok()?)?, "\\u{}".len() + len))
}

fn hides(c: char) -> bool { unseen(c) || matches!(c, '\u{2028}' | '\u{2029}') }

/// Text from the assistant that is to be stored: refused rather than changed.
pub fn check<'a>(what: &str, s: &'a str, longest: usize) -> Result<&'a str, String> {
    if s.trim().is_empty() { return Err(format!("{what} is empty")) }
    if s.chars().count() > longest { return Err(format!("{what} is longer than {longest} characters")) }
    if clean(s) != s { return Err(format!("{what} has characters that can't be seen")) }
    Ok(s)
}

fn unseen(c: char) -> bool {
    c.is_control() || matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
        | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_path_shows_what_it_hides_and_still_works() {
        for (real, shown) in [("/a/b c é 日本 🎄.jpg", "/a/b c é 日本 🎄.jpg"), ("/a\u{202e}gpj.x", r"/a\u{202e}gpj.x"), ("/t\u{e0041}\u{2028}\n", r"/t\u{e0041}\u{2028}\u{a}"),
            (r"C:\up\u{41}\u{zz}\u{", r"C:\up\u{5c}u{41}\u{zz}\u{"), (r"/a\u{202e}", r"/a\u{5c}u{202e}"), (r"\\u{5c}u{5c}", r"\\u{5c}u{5c}u{5c}")] {
            let mut v = serde_json::json!({ "files": [{ "path": real }] });
            show(&mut v);
            assert_eq!(v["files"][0]["path"], shown);
            assert_eq!(path(shown), PathBuf::from(real), "{shown}");
        }
        assert_eq!(path("/a\u{202e}"), PathBuf::from("/a\u{202e}"), "as it is works too");
    }
    #[test]
    fn hidden_and_endless_text_is_tamed() {
        assert_eq!(clean("a\u{202e}gpj.exe\u{200b}\u{7}\nb"), "agpj.exe b");
        assert_eq!(clean("tag\u{e0041}\u{e0042}"), "tag");
        assert_eq!(clean("Zoë 日本 🎄"), "Zoë 日本 🎄");
        let long = clean(&"é".repeat(5_000));
        assert!(long.ends_with(CUT) && long.chars().count() == LONGEST + CUT.len());
        assert!(check("a keyword", "fine", 10).is_ok());
        for no in ["", "  ", "a\nb", "a\u{202e}", "much too long"] { assert!(check("a keyword", no, 10).is_err(), "{no:?}") }
    }
}
