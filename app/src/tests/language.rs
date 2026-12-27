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
