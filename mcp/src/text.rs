//! Text that came from a file, made safe to show. Whoever made the file chose
//! it, so it may be long, invisible, or written to mislead.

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
        | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e0fff}')
}

#[cfg(test)]
mod tests {
    use super::*;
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
