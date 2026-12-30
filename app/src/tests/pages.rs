//! Looking through the pages of a PDF.
use super::*;

/// Pages of 200 by 100 points, each in one colour.
fn pdf(colours: &[&str]) -> String {
    let kids: String = (0..colours.len()).map(|i| format!("{} 0 R ", 3 + 2 * i)).collect();
    let mut out = format!("%PDF-1.4\n1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n2 0 obj\n<</Type/Pages/Kids[{kids}]/Count {}>>\nendobj\n", colours.len());
    for (i, c) in colours.iter().enumerate() {
        let draw = format!("{c} rg 0 0 200 100 re f");
        out += &format!("{} 0 obj\n<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Contents {} 0 R>>\nendobj\n", 3 + 2 * i, 4 + 2 * i);
        out += &format!("{} 0 obj\n<</Length {}>>stream\n{draw}\nendstream\nendobj\n", 4 + 2 * i, draw.len());
    }
    out + "trailer<</Root 1 0 R>>\n%%EOF\n"
}
fn desk() -> (Scratch, Scratch, Screen, Bridge) {
    let (d, home) = (scratch(), scratch());
    fs::write(d.join("a.pdf"), pdf(&["1 0 0", "0 1 0", "0 0 1"])).unwrap();
    fs::write(d.join("b.pdf"), pdf(&["1 0 0"])).unwrap();
    fs::write(d.join("c.pdf"), "%PDF-1.4 nothing").unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle_files(&mut b);
    (d, home, s, b)
}
fn wait(s: &Screen, b: &mut Bridge, what: &str) {
    let start = Instant::now();
    while !s.rest(b).iter().any(|t| t.text == what) { assert!(start.elapsed() < WAIT, "never came: {what}"); std::thread::sleep(Duration::from_millis(5)) }
}
fn has_bar(s: &Screen, b: &mut Bridge) -> bool { s.rest(b).iter().any(|t| t.text.starts_with("Page ")) }

#[test]
fn the_keys_and_the_buttons_go_through_the_pages() {
    let (_d, _home, s, mut b) = desk();
    b.act(Act::Pick(0));
    wait(&s, &mut b, "Page 1 of 3");
    assert!(!Command::PageBefore.enabled(&b) && Command::PageAfter.enabled(&b));
    s.press(&mut b, Command::PageAfter.shortcut().unwrap());
    wait(&s, &mut b, "Page 2 of 3");
    b.act(Act::Review(true));
    wait(&s, &mut b, "Page 2 of 3");
    for _ in 0..3 { s.press(&mut b, Command::PageAfter.shortcut().unwrap()) }
    wait(&s, &mut b, "Page 3 of 3");
    assert!(Command::PageBefore.enabled(&b) && !Command::PageAfter.enabled(&b), "it ends there");
    assert!(b.review && b.files.cursor == 0, "and stays with this file");
    // The button on the left.
    let bar = s.rest(&mut b).iter().find(|t| t.text == "Page 3 of 3").unwrap().at.center();
    s.click(&mut b, bar - vec2(79.0, 0.0));
    wait(&s, &mut b, "Page 2 of 3");
    assert!(b.review);
}

#[test]
fn another_file_starts_at_its_first_page_and_one_page_or_none_needs_no_buttons() {
    let (d, _home, s, mut b) = desk();
    b.act(Act::Pick(0));
    wait(&s, &mut b, "Page 1 of 3");
    b.act(Act::TurnPage(true));
    for other in [1, 2] {
        b.act(Act::Pick(other));
        for _ in 0..20 { assert!(!has_bar(&s, &mut b)); std::thread::sleep(Duration::from_millis(5)) }
        assert!(!Command::PageAfter.enabled(&b) && !Command::PageBefore.enabled(&b));
    }
    b.act(Act::Pick(0));
    wait(&s, &mut b, "Page 1 of 3");
    assert!(fs::read_to_string(d.join("a.pdf")).unwrap() == pdf(&["1 0 0", "0 1 0", "0 0 1"]), "nothing is written to it");
}
