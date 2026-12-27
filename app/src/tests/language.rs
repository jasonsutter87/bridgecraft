//! Another language in the whole window, at once and without a restart.
use super::*;
use crate::lang;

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
