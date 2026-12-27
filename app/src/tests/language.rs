//! Another language in the whole window, at once and without a restart.
use super::*;
use crate::lang;
use crate::text::facet_text;

#[test]
fn the_language_changes_at_once_and_is_remembered() {
    let (d, home) = (scratch(), scratch());
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    let german = lang::ALL.iter().find(|l| l.code == "de").unwrap();
    s.click_text(&mut b, "Window");
    s.click_text(&mut b, "Language");
    s.click_text(&mut b, "Deutsch");
    assert_eq!(lang::now().code, "de");
    assert_eq!(lang::chosen(&b.config).unwrap().code, german.code);
    let words: Vec<String> = s.rest(&mut b).iter().map(|t| t.text.clone()).collect();
    assert!(words.iter().any(|w| w == "Fenster") && !words.iter().any(|w| w == "Window"), "{words:?}");
    lang::set(&lang::ALL[0]);
    open(&s.ctx, &d, &home);
    assert_eq!(lang::now().code, "de", "the next start");
}

#[test]
fn a_label_chosen_in_another_language_is_saved_in_english() {
    let (d, home) = (scratch(), scratch());
    let file = d.join("a.png");
    picture(&file);
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    lang::set(lang::ALL.iter().find(|l| l.code == "de").unwrap());
    b.act(Act::SelectAll);
    s.click_text(&mut b, lang::t("Label"));
    s.click_text(&mut b, lang::t("Red"));
    until(&mut b, "the label in the file", |_| meta::read(&file).is_ok_and(|t| t.label == "Red"));
    assert_eq!(facet_text(Facet::Label, "Red"), lang::t("Red"), "shown in the language");
}

#[test]
fn dates_and_sizes_follow_the_language() {
    use crate::text::{day_words, month_words, size_words};
    let d = jiff::civil::date(2025, 6, 14);
    let of = |code: &str| { lang::set(lang::ALL.iter().find(|l| l.code == code).unwrap()); (day_words(d, d.tomorrow().unwrap().tomorrow().unwrap()), month_words(d)) };
    let is = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(of("en"), is("Saturday, 14 June 2025", "June 2025"));
    assert!(size_words(5_250_000).contains('.') && size_words(1) == "1 byte" && size_words(12) == "12 bytes");
    assert_eq!(of("de"), is("Samstag, 14. Juni 2025", "Juni 2025"));
    assert!(size_words(5_250_000).contains(',') && !size_words(5_250_000).contains('.'));
    assert_eq!(of("pl"), is("sobota, 14 czerwca 2025", "czerwiec 2025"));
    assert_eq!(of("ja"), is("2025年6月14日土曜日", "2025年6月"));
    assert_eq!(day_words(d, d.tomorrow().unwrap()), "昨日");
}
