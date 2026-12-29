//! Help > About, and who it thanks.
use super::*;
use crate::about;

#[path = "../../contributors.rs"]
mod contributors;

fn at_height(height: f32) -> (Scratch, Scratch, Screen, Bridge) {
    let (d, home) = (scratch(), scratch());
    let s = Screen::new(vec2(820.0, height));
    let b = open(&s.ctx, &d, &home);
    (d, home, s, b)
}

#[test]
fn help_says_what_this_is_and_who_made_it() {
    let (_d, _home, s, mut b) = at_height(860.0);
    b.graphics = Some("Example Graphics 7".into());
    s.click_text(&mut b, "Help");
    s.click_text(&mut b, "About BridgeCraft");
    let t = s.rest(&mut b);
    let shown = |what: &str| t.iter().any(|t| t.text == what && t.clip.contains_rect(t.at) && Rect::from_min_size(pos2(0.0, 0.0), s.size).contains_rect(t.at));
    assert!(shown("BridgeCraft") && shown(concat!("Version ", env!("CARGO_PKG_VERSION"))));
    assert!(shown("Drawn by Example Graphics 7"));
    for (name, to) in about::links() { assert!(shown(name) && ["https://trybridgecraft.com/", "https://github.com/jasonsutter87/bridgecraft"].iter().any(|ours| to.starts_with(ours)), "{name}") }
    if about::contributors().next().is_some() { assert!(t.iter().any(|t| t.text == "Thank you")) }
    assert!(about::ideas().any(|n| n == "u/Pendulla") && t.iter().any(|t| t.text.contains("u/Pendulla") && t.clip.contains_rect(t.at)));
    // The sponsors have a list of their own, and it shows without scrolling.
    let sponsors = t.iter().find(|t| t.text == "To our sponsors:").unwrap();
    assert!(t.iter().any(|t| t.text == about::SPONSORS.join(", ") && t.at.min.y > sponsors.at.min.y && t.clip.contains_rect(t.at)));
    assert!(shown(&format!("Private sponsors: {}", about::PRIVATE_SPONSORS)));
    s.click_text(&mut b, "Close");
    assert_eq!(b.forms.dialog, Dialog::None);
}

#[test]
fn there_is_always_a_way_out_however_much_is_unfolded() {
    // The smallest window the app allows, and one that is full once the licence is open.
    for (height, unfold) in [(520.0, false), (760.0, true)] {
        let (_d, _home, s, mut b) = at_height(height);
        b.act(Act::Ask(Dialog::About));
        if unfold {
            // The window moves until it knows its size.
            s.rest(&mut b);
            s.click_text(&mut b, "Familjen Grotesk font · SIL Open Font License 1.1");
            until(&mut b, "the licence unfolds", |b| s.rest(b).iter().any(|t| t.text.contains("PERMISSION & CONDITIONS")));
        }
        let t = s.rest(&mut b);
        let close = t.iter().find(|t| t.text == "Close").unwrap().at;
        assert!(close.max.y < height, "{height}: {close:?}");
        s.click_text(&mut b, "Close");
        assert_eq!(b.forms.dialog, Dialog::None);
    }
}

#[test]
fn a_long_list_of_people_stays_in_the_window() {
    let ctx = egui::Context::default();
    let names: Vec<String> = (0..500).map(|n| format!("Person {n}")).collect();
    let mut tall = 0.0;
    for _ in 0..3 {
        let mut out = ctx.run_ui(Default::default(), |ui| { about::thanks(ui, names.iter().map(String::as_str), names.iter().map(String::as_str), names.iter().map(String::as_str), 3); tall = ui.min_rect().height() });
        out.textures_delta.clear();
    }
    assert!(tall > 100.0 && tall < 260.0, "{tall}");
    let mut out = ctx.run_ui(Default::default(), |ui| { about::thanks(ui, std::iter::empty(), std::iter::empty(), std::iter::empty(), 0); tall = ui.min_rect().height() });
    out.textures_delta.clear();
    assert!(tall < 1.0, "no empty heading");
}

#[test]
fn everyone_is_thanked_once_and_programs_are_not() {
    let log = "Ann Lee\tann@example.com\n\
        dependabot[bot]\t49699333+dependabot[bot]@users.noreply.github.com\n\
        Bo\t12+BoB@users.noreply.github.com\n\
        Ann L.\tAnn@Example.com\n\
        Robert\tbob@users.noreply.github.com\n\
        ann lee\tother@example.com\n\
        GitHub\tnoreply@github.com\n\
        \tnobody@example.com\n\
        no tab here\n\
        Zo\u{202e}\u{eb}\u{200b}  X\tzoe@example.com\n";
    assert_eq!(contributors::from_log(log), ["Ann Lee", "Bo", "Zo\u{eb} X"]);
    assert_eq!(contributors::from_log(&format!("{}\ta@example.com", "n".repeat(500)))[0].len(), 60);
    assert!(contributors::from_log("").is_empty());
}

#[test]
fn everyone_whose_idea_was_used_is_thanked() {
    let text = "# Changelog\n\n## Next\n\n- New. Thanks to @Cy, and to @bo\n- Mail me@example.com, or ask @nobody\n\n## 1\n\n- A long one. Thanks to\n  u/An-n_1 on Reddit, and to @Bo on GitHub, who also\n  helped\n- Thanks to @coder\n\nMore about @someone\n";
    assert_eq!(contributors::from_changelog(text, &["Coder".into()]), ["u/An-n_1", "Bo", "Cy"]);
    assert_eq!(contributors::from_changelog(&text.replace('\n', "\r\n"), &[]), ["coder", "u/An-n_1", "Bo", "Cy"]);
    assert!(contributors::from_changelog("", &[]).is_empty());
}

#[test]
fn people_are_called_what_they_asked_for_and_only_once() {
    let code = contributors::from_log("evanwitek\ta@example.com\nBo\tb@example.com");
    assert_eq!(contributors::called(&code), ["Evan Witek", "Bo"]);
    let ideas = |code: &[String]| contributors::called(&contributors::from_changelog("\n- New. Thanks to Evan Witek (@evanwitek)\n", code));
    assert_eq!((ideas(&code), ideas(&[])), (vec![], vec!["Evan Witek".to_string()]));
    let all: Vec<_> = about::contributors().chain(about::ideas()).collect();
    assert_eq!(all.iter().filter(|n| n.replace(' ', "").eq_ignore_ascii_case("evanwitek")).collect::<Vec<_>>(), [&"Evan Witek"]);
}
