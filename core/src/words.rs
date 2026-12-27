//! What the core says to people, in the language of the app. The English words stay where they are
//! used, inside `t`, `tr!` and `tn`. The app says how they are translated. A program that doesn't,
//! such as the server for assistants, speaks English.
use std::sync::OnceLock;

/// How words are translated: those that are always the same, and those for one or for many.
#[derive(Clone, Copy)]
pub struct Speaker { pub words: fn(&'static str) -> &'static str, pub count: fn(&'static str, &'static str, usize) -> String }
static SPEAKER: OnceLock<Speaker> = OnceLock::new();
/// The first one stays.
pub fn speak_with(s: Speaker) { let _ = SPEAKER.set(s); }

pub fn t(english: &'static str) -> &'static str { SPEAKER.get().map_or(english, |s| (s.words)(english)) }

/// `tn("{n} file", "{n} files", 3)`.
pub fn tn(one: &'static str, many: &'static str, n: usize) -> String {
    match SPEAKER.get() { Some(s) => (s.count)(one, many, n), None => fill(if n == 1 { one } else { many }, &[("n", &n.to_string())]) }
}

/// `t` for words with something in them: `tr!("Take {name} out of this menu", name)`. The names stay
/// in braces, because languages put them in another order.
#[macro_export]
macro_rules! tr { ($english:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => { $crate::words::fill($crate::words::t($english), &[$((stringify!($name), &$crate::tr!(@ $name $($value)?).to_string())),+]) };
    (@ $name:ident $value:expr) => { $value }; (@ $name:ident) => { $name } }
/// Goes through the words once, so that braces in what is put in, such as a file's name, are left alone.
pub fn fill(words: &str, with: &[(&str, &str)]) -> String {
    let (mut out, mut rest) = (String::with_capacity(words.len() + 16), words);
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((name, after)) = after.split_once('}') else { out.push('{'); rest = after; continue };
        match with.iter().find(|w| w.0 == name) { Some(w) => out.push_str(w.1), None => { out.push('{'); out.push_str(name); out.push('}') } }
        rest = after;
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_english_until_the_app_says_how() {
        let name = "{n}.jpg";
        assert_eq!((t("the file is locked"), tr!("{name}: it is a link", name)), ("the file is locked", "{n}.jpg: it is a link".into()));
        assert_eq!([1, 2].map(|n| tn("{n} file", "{n} files", n)), ["1 file", "2 files"]);
    }
}
