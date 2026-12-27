//! The languages of the app. The English words stay where they are used, inside `t` or `tr!`, and
//! each language has a list in app/lang that gives its own for them. What a list lacks shows in English.
//!
//! What is saved in photos, and the names that a rename makes, never go through here.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// A language: its code, its own name for itself, its name in English, and its list.
pub struct Language { pub code: &'static str, pub name: &'static str, pub english: &'static str, list: &'static str }
impl Language {
    /// All its words, with its name.
    #[cfg(test)]
    pub fn words(&self) -> String { read(self.list).map(|p| p.1).chain([self.name]).collect() }
}
macro_rules! languages { ($($code:literal $name:literal $english:literal),* $(,)?) => {
    /// English first, which has no list.
    pub const ALL: &[Language] = &[Language { code: "en", name: "English", english: "English", list: "" }, $(Language { code: $code, name: $name, english: $english, list: include_str!(concat!("../lang/", $code, ".txt")) }),*];
} }
languages! {
    "de" "Deutsch" "German", "es" "Español" "Spanish", "fr" "Français" "French", "id" "Bahasa Indonesia" "Indonesian", "it" "Italiano" "Italian",
    "ja" "日本語" "Japanese", "ko" "한국어" "Korean", "lo" "ລາວ" "Lao", "nl" "Nederlands" "Dutch", "pl" "Polski" "Polish", "pt" "Português" "Portuguese",
    "th" "ไทย" "Thai", "tr" "Türkçe" "Turkish", "vi" "Tiếng Việt" "Vietnamese", "zh" "中文" "Chinese",
}

/// Tests run side by side, so each has its own. In the app all threads share one.
#[cfg(not(test))]
mod now {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    static NOW: AtomicUsize = AtomicUsize::new(0);
    pub fn get() -> usize { NOW.load(Relaxed) }
    pub fn set(n: usize) { NOW.store(n, Relaxed) }
}
#[cfg(test)]
mod now {
    use std::cell::Cell;
    thread_local! { static NOW: Cell<usize> = const { Cell::new(0) } }
    pub fn get() -> usize { NOW.get() }
    pub fn set(n: usize) { NOW.set(n) }
}
pub fn now() -> &'static Language { &ALL[now::get()] }
/// Changes what is drawn from the next frame on.
pub fn set(l: &Language) { now::set(ALL.iter().position(|a| a.code == l.code).unwrap_or(0)) }

type List = HashMap<&'static str, &'static str>;
fn list() -> &'static List {
    static LISTS: OnceLock<Vec<OnceLock<List>>> = OnceLock::new();
    let n = now::get();
    LISTS.get_or_init(|| ALL.iter().map(|_| OnceLock::new()).collect())[n].get_or_init(|| read(ALL[n].list).collect())
}
/// Pairs of lines, the English one first, with an empty line between them. Lines with # are notes.
fn read(list: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mut lines = list.lines().filter(|l| !l.is_empty() && !l.starts_with('#'));
    std::iter::from_fn(move || Some((lines.next()?, lines.next()?)))
}

/// These words in the language of the app.
pub fn t(english: &'static str) -> &'static str { list().get(english).copied().unwrap_or(english) }

/// `t` for words with something in them: `tr!("Take {name} out of this menu", name)`. The names stay
/// in braces, because languages put them in another order.
#[macro_export]
macro_rules! tr { ($english:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => { $crate::lang::fill($crate::lang::t($english), &[$((stringify!($name), &$crate::tr!(@ $name $($value)?).to_string())),+]) };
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

/// Between the forms of a word for different numbers.
pub const FORMS: &str = " | ";
/// `tn("{n} file", "{n} files", 3)`. A list has the second one, with as many forms as `form` knows.
pub fn tn(one: &'static str, many: &'static str, n: usize) -> String {
    let words = match list().get(many) { Some(w) => w.split(FORMS).nth(form(now().code, n)).or_else(|| w.split(FORMS).last()).unwrap_or(many), None if n == 1 => one, None => many };
    fill(words, &[("n", &n.to_string())])
}
/// Which form a number takes, after the plural rules of the Unicode CLDR.
fn form(code: &str, n: usize) -> usize {
    match code {
        "id" | "ja" | "ko" | "lo" | "th" | "vi" | "zh" => 0,
        "fr" | "pt" => usize::from(n > 1),
        "pl" => match (n, n % 10, n % 100) { (1, ..) => 0, (_, 2..=4, t) if !(12..=14).contains(&t) => 1, _ => 2 },
        _ => usize::from(n != 1),
    }
}
#[cfg(test)]
fn forms(code: &str) -> usize { (0..200).map(|n| form(code, n)).max().unwrap_or(0) + 1 }

/// Whether 1.5 is written 1,5.
pub fn has_comma() -> bool { !matches!(now().code, "en" | "ja" | "ko" | "th" | "zh") }

/// The first of these that we have. "pt-BR" is Portuguese to us.
fn known(wanted: impl IntoIterator<Item = String>) -> &'static Language {
    wanted.into_iter().find_map(|w| { let code = w.split(['-', '_', '.']).next()?.to_lowercase(); ALL.iter().find(|l| l.code == code) }).unwrap_or(&ALL[0])
}
fn file(config: &Path) -> PathBuf { config.join("language") }
/// What someone chose, if they did.
pub fn chosen(config: &Path) -> Option<&'static Language> {
    const LONGEST: u64 = 16;
    let b = bridgecraft_core::files::read(&file(config), LONGEST).ok()?;
    ALL.iter().find(|l| l.code.as_bytes() == b.trim_ascii())
}
/// `None` goes along with the computer.
pub fn choose(config: &Path, l: Option<&Language>) -> std::io::Result<()> {
    let at = file(config);
    match l {
        Some(l) => { bridgecraft_core::disk::create_dir_all(config)?; bridgecraft_core::fsutil::replace(&at, l.code.as_bytes())? }
        None => bridgecraft_core::fsutil::remove_if_there(&at)?,
    }
    start(config);
    Ok(())
}
/// Sets the language that was chosen, or that of the computer.
pub fn start(config: &Path) { set(chosen(config).unwrap_or_else(computers)) }
/// Tests are in English, whatever computer they run on.
fn computers() -> &'static Language { if cfg!(test) { &ALL[0] } else { known(sys_locale::get_locales()) } }

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The words in the code that go through `t`, `tr!` and `tn`, or are in a list whose words do.
    fn used() -> BTreeSet<String> {
        fn sources(d: &Path, out: &mut Vec<PathBuf>) {
            for p in std::fs::read_dir(d).unwrap().map(|e| e.unwrap().path()) {
                if p.is_dir() { if !p.ends_with("tests") { sources(&p, out) } }
                else if p.extension().is_some_and(|e| e == "rs") && !p.ends_with("lang.rs") && !p.ends_with("shot.rs") { out.push(p) }
            }
        }
        let mut all = vec![];
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        all.iter().flat_map(|p| words_in(&std::fs::read_to_string(p).unwrap())).collect()
    }
    fn words_in(code: &str) -> Vec<String> {
        let code = code.split("#[cfg(test)]\nmod tests").next().unwrap();
        let mut out = vec![];
        for (start, all) in [("t(\"", 1), ("tr!(\"", 1), ("tn(\"", 2)] {
            for (at, _) in code.match_indices(start) {
                if code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.') { continue }
                let mut rest = &code[at + start.len() - 1..];
                let mut found = vec![];
                for _ in 0..all { let (w, after) = literal(rest); found.push(w); rest = after.trim_start_matches([',', ' ']); }
                // A list has only the last one, which holds all forms.
                out.extend(found.pop());
            }
        }
        out
    }
    /// The text that starts here, and what comes after it.
    fn literal(code: &str) -> (String, &str) {
        let (mut out, mut chars) = (String::new(), code.char_indices().skip(1));
        while let Some((i, c)) = chars.next() {
            match c { '"' => return (out, &code[i + 1..]), '\\' => match chars.next() { Some((_, 'n')) => out.push('\n'), Some((_, c)) => out.push(c), None => break }, c => out.push(c) }
        }
        panic!("a text without an end: {code:.60}")
    }
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    fn holes(words: &str) -> BTreeSet<&str> { words.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|p| p.0).collect() }

    #[test]
    fn every_language_has_every_word() {
        let used = used();
        assert!(used.len() > 40, "{}", used.len());
        let mut wrong = vec![];
        for l in &ALL[1..] {
            let list: List = read(l.list).collect();
            assert_eq!(list.len(), read(l.list).count(), "{} has something twice", l.code);
            for w in &used { if !list.contains_key(w.as_str()) { wrong.push(format!("{} lacks: {w}", l.code)) } }
            for (english, own) in &list {
                if !used.contains(*english) { wrong.push(format!("{} has what nobody uses: {english}", l.code)) }
                let parts: Vec<&str> = own.split(FORMS).collect();
                // One for a month alone, and one for beside a day.
                let is_month = MONTHS.contains(english) && parts.len() == 2;
                if !is_month && parts.len() > 1 && parts.len() != forms(l.code) || english.starts_with("{n} ") && parts.len() != forms(l.code) { wrong.push(format!("{} needs {} forms: {own}", l.code, forms(l.code))) }
                for p in parts { if holes(p) != holes(english) { wrong.push(format!("{} has other names in braces: {p}", l.code)) } }
                if english.ends_with('…') != own.ends_with('…') { wrong.push(format!("{}: … says that it asks something first: {own}", l.code)) }
            }
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong[..wrong.len().min(60)].join("\n"));
    }

    /// Addresses, such as trybridgecraft.com. Not "z.B.", which German has.
    fn addresses(words: &str) -> BTreeSet<&str> {
        words.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '.' | '-' | '/' | ':')).map(|w| w.trim_matches(['.', ':', '/', '-']))
            .filter(|w| w.contains("//") || w.split('.').count() > 1 && w.split('.').all(|p| p.len() > 1)).collect()
    }
    /// They draw nothing, or turn around what comes after them.
    fn is_hidden(c: char) -> bool { c.is_control() || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e0fff}') }

    /// Anyone can send us a translation, and few of us can read it.
    #[test]
    fn no_language_hides_something_or_names_another_address() {
        assert_eq!(addresses("Siehe z.B. evil.example. Oder https://x/y"), ["evil.example", "https://x/y"].into());
        for l in &ALL[1..] {
            // By line, because Git ends them in its own way on Windows.
            assert!(!l.list.lines().flat_map(str::chars).any(is_hidden), "{}", l.code);
            for (english, own) in read(l.list) { assert!(addresses(own).is_subset(&addresses(english)), "{}: {own}", l.code) }
        }
    }

    #[test]
    fn what_is_put_in_is_left_alone() {
        assert_eq!(fill("{b} and {a}", &[("a", "{b}"), ("b", "1")]), "1 and {b}");
        assert_eq!(fill("50 { {x} }", &[("a", "1")]), "50 { {x} }");
    }

    #[test]
    fn numbers_take_their_forms() {
        let of = |code: &str| [0, 1, 2, 5, 12, 22, 112].map(|n| form(code, n));
        assert_eq!(of("de"), [1, 0, 1, 1, 1, 1, 1]);
        assert_eq!(of("fr"), [0, 0, 1, 1, 1, 1, 1]);
        assert_eq!(of("pl"), [2, 0, 1, 2, 2, 1, 2]);
        assert_eq!(of("ja"), [0; 7]);
    }

    #[test]
    fn the_computers_language_or_the_one_that_was_chosen() {
        let of = |all: &[&str]| known(all.iter().map(|s| s.to_string())).code;
        assert_eq!((of(&["pt-BR"]), of(&["zh_CN.UTF-8"]), of(&["sv", "DE-at"]), of(&["sv"]), of(&[])), ("pt", "zh", "de", "en", "en"));
        let d = tempfile::tempdir().unwrap();
        assert!(chosen(d.path()).is_none());
        choose(d.path(), ALL.iter().find(|l| l.code == "ja")).unwrap();
        assert_eq!((chosen(d.path()).unwrap().code, now().code), ("ja", "ja"));
        std::fs::write(file(d.path()), "xx").unwrap();
        assert!(chosen(d.path()).is_none());
        choose(d.path(), None).unwrap();
        assert!(chosen(d.path()).is_none() && now().code == "en");
    }
}
