//! The languages of the app. The English words stay where they are used, inside `t` or `tr!`, and
//! each language has a list in app/lang that gives its own for them. What a list lacks shows in English.
//!
//! What is saved in photos, and the names that a rename makes, never go through here.
pub use bridgecraft_core::words::fill;
use bridgecraft_core::words::{speak_with, Speaker};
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
    "th" "ไทย" "Thai", "tr" "Türkçe" "Turkish", "vi" "Tiếng Việt" "Vietnamese", "zh-tw" "繁體中文" "Chinese (Traditional)", "zh" "简体中文" "Chinese (Simplified)",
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
pub fn set(l: &Language) {
    // What the core says goes through here too.
    speak_with(Speaker { words: t, count: tn });
    now::set(ALL.iter().position(|a| a.code == l.code).unwrap_or(0))
}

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
        "id" | "ja" | "ko" | "lo" | "th" | "vi" | "zh" | "zh-tw" => 0,
        "fr" | "pt" => usize::from(n > 1),
        "pl" => match (n, n % 10, n % 100) { (1, ..) => 0, (_, 2..=4, t) if !(12..=14).contains(&t) => 1, _ => 2 },
        _ => usize::from(n != 1),
    }
}
#[cfg(test)]
fn forms(code: &str) -> usize { (0..200).map(|n| form(code, n)).max().unwrap_or(0) + 1 }

/// Whether 1.5 is written 1,5.
pub fn has_comma() -> bool { !matches!(now().code, "en" | "ja" | "ko" | "th" | "zh" | "zh-tw") }

/// The first of these that we have. "pt-BR" is Portuguese to us.
fn known(wanted: impl IntoIterator<Item = String>) -> &'static Language {
    wanted.into_iter().find_map(|w| { let code = code_of(&w); ALL.iter().find(|l| l.code == code) }).unwrap_or(&ALL[0])
}
/// Chinese is written in two ways. Systems name the way ("zh-Hant-TW"), or only the place ("zh_TW.UTF-8").
fn code_of(wanted: &str) -> String {
    let wanted = wanted.to_lowercase();
    let mut parts = wanted.split(['-', '_', '.', '@']);
    let code = parts.next().unwrap_or_default();
    let rest: Vec<&str> = parts.collect();
    let traditional = rest.contains(&"hant") || !rest.contains(&"hans") && rest.iter().any(|p| ["tw", "hk", "mo"].contains(p));
    if code == "zh" && traditional { "zh-tw".into() } else { code.into() }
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
                else if p.extension().is_some_and(|e| e == "rs") && !["lang.rs", "shot.rs", "words.rs", "tests.rs"].iter().any(|n| p.ends_with(n)) { out.push(p) }
            }
        }
        let (mut all, top) = (vec![], Path::new(env!("CARGO_MANIFEST_DIR")).join(".."));
        for part in ["app", "core", "room"] { sources(&top.join(part).join("src"), &mut all) }
        let read = |p: &Path| std::fs::read_to_string(p).unwrap();
        all.iter().flat_map(|p| words_in(&read(p))).chain(words_of_page(&read(&top.join("web/page/index.html")))).chain(words_in(&read(&top.join("web/page/app.js")))).collect()
    }
    /// What stands between the tags, and the names for screen readers.
    fn words_of_page(html: &str) -> Vec<String> {
        let shown = html.split("<noscript>").next().unwrap();
        let between = shown.split('>').skip(1).filter_map(|p| p.split_once('<')).map(|p| p.0);
        let named = shown.split("aria-label=\"").skip(1).filter_map(|p| p.split_once('"')).map(|p| p.0);
        between.chain(named).map(str::trim).filter(|w| !w.is_empty() && *w != "BridgeCraft").map(str::to_owned).collect()
    }
    fn words_in(code: &str) -> Vec<String> {
        let code = code.split("#[cfg(test)]\nmod tests").next().unwrap();
        let mut out = vec![];
        for (start, all) in [("t(\"", 1), ("t('", 1), ("tr!(\"", 1), ("tn(\"", 2)] {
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
        let (mut out, mut chars, end) = (String::new(), code.char_indices().skip(1), code.chars().next().unwrap());
        while let Some((i, c)) = chars.next() {
            match c { _ if c == end => return (out, &code[i + 1..]), '\\' => match chars.next() { Some((_, 'n')) => out.push('\n'), Some((_, c)) => out.push(c), None => break }, c => out.push(c) }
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
        // All that is missing, for whoever translates.
        if let Ok(to) = std::env::var("BRIDGECRAFT_MISSING_WORDS") { std::fs::write(to, wrong.join("\n")).unwrap() }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong[..wrong.len().min(60)].join("\n"));
    }

    /// Addresses, such as trybridgecraft.com. Not "z.B.", which German has.
    fn addresses(words: &str) -> BTreeSet<&str> {
        words.split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '.' | '-' | '/' | ':')).map(|w| w.trim_matches(['.', ':', '/', '-']))
            .filter(|w| w.contains("//") || w.split('.').count() > 1 && w.split('.').all(|p| p.len() > 1)).collect()
    }
    /// They draw nothing, or turn around what comes after them.
    fn is_hidden(c: char) -> bool { c.is_control() || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e0fff}') }

    /// The alphabet of the language itself, Latin and common signs. A Cyrillic "о" looks like ours.
    fn is_of(code: &str, c: char) -> bool {
        let own = match code {
            "ja" => matches!(c, '\u{3001}'..='\u{30ff}' | '\u{4e00}'..='\u{9fff}'),
            "zh" | "zh-tw" => matches!(c, '\u{3001}'..='\u{301f}' | '\u{4e00}'..='\u{9fff}'),
            "ko" => matches!(c, '\u{ac00}'..='\u{d7a3}'),
            "th" => matches!(c, '\u{e01}'..='\u{e5b}'),
            "lo" => matches!(c, '\u{e81}'..='\u{edf}'),
            _ => false,
        };
        // Signs of double width, but not its letters.
        let wide = matches!(code, "ja" | "zh" | "zh-tw") && matches!(c, '\u{ff01}'..='\u{ff0f}' | '\u{ff1a}'..='\u{ff1f}');
        own || wide || matches!(c, ' '..='~' | '\u{a0}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}' | '\u{2010}'..='\u{2027}' | '→') && !is_hidden(c)
    }

    /// Whoever adds a file also adds its language, or none of the tests here would look at it.
    #[test]
    fn every_file_is_a_language() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("lang");
        let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        files.sort();
        assert_eq!(files, ALL[1..].iter().map(|l| format!("{}.txt", l.code)).collect::<Vec<_>>());
    }

    /// Anyone can send us a translation, and few of us can read it.
    #[test]
    fn no_language_hides_something_or_names_another_address() {
        assert_eq!(addresses("Siehe z.B. evil.example. Oder https://x/y"), ["evil.example", "https://x/y"].into());
        assert_eq!(addresses(&plain("evil[.]example, evil。example")), ["evil.example"].into());
        for c in ['о', '\u{2800}', '\u{3164}', '\u{115f}', '\u{fe0f}', '\u{34f}', '\u{200b}', '\u{202e}', '\u{ad}', 'ａ'] { assert!(!ALL.iter().any(|l| is_of(l.code, c)), "{c:?}") }
        // Other ways to write the dot of an address.
        fn plain(text: &str) -> String { text.replace(['[', ']'], "").replace('。', ".") }
        for l in &ALL[1..] {
            // By line, because Git ends them in its own way on Windows.
            if let Some(c) = l.list.lines().flat_map(str::chars).find(|c| !is_of(l.code, *c)) { panic!("{} has {c:?}", l.code) }
            for (english, own) in read(l.list) { assert!(addresses(&plain(own)).is_subset(&addresses(english)), "{}: {own}", l.code) }
        }
    }

    #[test]
    fn what_is_put_in_is_left_alone() {
        assert_eq!(fill("{b} and {a}", &[("a", "{b}"), ("b", "1")]), "1 and {b}");
        assert_eq!(fill("50 { {x} }", &[("a", "1")]), "50 { {x} }");
    }

    #[test]
    fn what_the_core_says_is_translated_too() {
        let gone = std::env::temp_dir().join("nothing is here.jpg");
        // Somewhere else, or there would be nothing to do.
        let to = tempfile::tempdir().unwrap();
        let said = || {
            use bridgecraft_core::moving::{carry_out, plan};
            carry_out(plan(std::slice::from_ref(&gone), to.path()), false, false, &Default::default(), &Default::default()).problems
        };
        set(&ALL[0]);
        assert_eq!(said(), ["nothing is here.jpg: it isn't there any more"]);
        set(ALL.iter().find(|l| l.code == "de").unwrap());
        assert_eq!(said(), ["nothing is here.jpg: es ist nicht mehr da"]);
        assert!(bridgecraft_core::words::tn("{n} files have another name than before", "{n} files have another name than before", 2).starts_with("2 Dateien"));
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
        assert_eq!((of(&["pt-BR"]), of(&["sv", "DE-at"]), of(&["sv"]), of(&[])), ("pt", "de", "en", "en"));
        for simplified in ["zh", "zh_CN.UTF-8", "zh-Hans-CN", "zh-SG", "zh-Hans-HK"] { assert_eq!(of(&[simplified]), "zh", "{simplified}") }
        for traditional in ["zh-TW", "zh_TW.UTF-8", "zh-Hant-TW", "zh-Hant", "zh-HK", "zh_MO"] { assert_eq!(of(&[traditional]), "zh-tw", "{traditional}") }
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
