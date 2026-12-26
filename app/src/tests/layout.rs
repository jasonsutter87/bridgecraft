//! Where things are, and what they look like.
use super::*;

const LONG: &str = "4a0dff54-87ba-4daa-b2bd-14de773ab61a Some Very Long Name 2304x4096 Some Very Long Name 2304x4096_20261218_092942_100.png";

#[test]
fn panels_sit_where_people_look_for_them() {
    let d = scratch();
    let home = scratch();
    for n in ["a.png", "b.png", "c.png"] { picture(&d.join(n)) }
    let s = Screen::new(vec2(1920.0, 1040.0));
    let mut b = open(&s.ctx, &d, &home);
    let t = s.rest(&mut b);
    let find = |name: &str| t.iter().find(|t| t.text == name).unwrap_or_else(|| panic!("{name} is missing")).at.min;
    let folder = d.file_name().unwrap().to_str().unwrap();
    let header = t.iter().filter(|t| t.text == folder).map(|t| t.at.min).max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    let (left, right) = (find("Collections"), find("Preview"));
    assert!(find("File").y < find("Name").y && find("Name").y < header.y, "menus, then one row, then the folder's tab");
    assert!(left.x < find("Filter").x && find("Favorites").y < left.y);
    assert!(left.x < header.x && header.x < right.x && right.y < find("Metadata").y);
    let count = find("3 items");
    assert!(count.x > left.x + 100.0 && count.x < right.x && count.y > 1000.0, "the item count belongs to the middle column");
    assert_eq!(b.look.columns, 4);
}

#[test]
fn selected_files_get_an_outline_and_no_fill() {
    let d = scratch();
    let home = scratch();
    for n in ["a.png", "b.png", "c.png"] { picture(&d.join(n)) }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    // Let the properties appear once first, so the columns have their final width.
    b.act(Act::Pick(0));
    s.rest(&mut b);
    for v in [View::Thumbnails, View::Details, View::List] {
        b.act(Act::View(v));
        b.act(Act::SelectNone);
        // Only the middle column: the side panels change with the selection.
        let fills = |all: &[Block]| all.iter().filter(|r| r.fill.a() > 0 && r.at.min.x > 205.0 && r.at.max.x < 975.0 && r.at.min.y > 100.0 && r.at.max.y < 820.0)
            .map(|r| (r.at, r.fill)).collect::<Vec<_>>();
        let gold = |all: &[Block]| all.iter().filter(|r| r.edge == color::GOLD).map(|r| r.at).collect::<Vec<_>>();
        let plain = s.blocks(&mut b);
        b.act(Act::Pick(0));
        b.act(Act::Click(1, egui::Modifiers::COMMAND));
        let picked = s.blocks(&mut b);
        assert_eq!(fills(&plain), fills(&picked), "{v:?}: selecting changed a fill");
        assert!(gold(&plain).is_empty() && gold(&picked).len() == 2, "{v:?}: each selected file has its own outline");
        if v == View::Thumbnails {
            let cell = gold(&picked)[0];
            assert!((cell.width() - cell.height()).abs() < 0.1, "around the picture, not the name");
            assert!(fills(&plain).contains(&(cell, color::SURFACE)));
        }
    }
}

#[test]
fn long_names_never_move_or_widen_a_panel() {
    let d = scratch();
    let home = scratch();
    picture(&d.join("a.png"));
    picture(&d.join(LONG));
    let deep = d.join(LONG.trim_end_matches(".png"));
    fs::create_dir(&deep).unwrap();
    picture(&deep.join("a.png"));
    for size in [vec2(820.0, 520.0), vec2(1360.0, 860.0)] {
        let s = Screen::new(size);
        let mut b = open(&s.ctx, &d, &home);
        let fixed = |t: &[Text]| ["Favorites", "Folders", "Collections", "Preview", "Metadata", "Keywords", "Reject"].map(|name| {
            // "Keywords" is also a filter group, further left.
            let t = t.iter().filter(|t| t.text == name).max_by(|a, b| a.at.min.x.total_cmp(&b.at.min.x)).unwrap_or_else(|| panic!("{name} is missing"));
            assert!(t.clip.expand(1.0).contains_rect(t.at), "{name} is cut off at {:?} by {:?}", t.at, t.clip);
            assert!(t.at.max.x <= size.x, "{name} is off the window");
            t.at.min.x
        });
        let pick = |b: &mut Bridge, name: &str| {
            let i = b.files.shown.iter().position(|&i| b.files.entries[i].path.ends_with(name)).unwrap();
            b.act(Act::Pick(i));
        };
        // Fonts round differently from one computer to the next. A fraction of a pixel isn't a move.
        let same = |a: &[f32; 7], b: [f32; 7]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.5);
        pick(&mut b, "a.png");
        let before = fixed(&s.rest(&mut b));
        pick(&mut b, LONG);
        assert!(same(&before, fixed(&s.rest(&mut b))), "a long file name moved something");
        b.act(Act::Favorite(deep.clone()));
        b.act(Act::NewCollection(LONG.into()));
        b.act(Act::Go(Place::Folder(deep.clone())));
        pick(&mut b, "a.png");
        assert!(same(&before, fixed(&s.rest(&mut b))), "a long folder name moved something");
        b.look.left_bottom ^= 1;
        assert!(same(&before, fixed(&s.rest(&mut b))), "a long collection name moved something");
        b.act(Act::Favorite(deep.clone()));
        b.act(Act::DeleteCollection(LONG.into()));
    }
}

#[test]
fn filter_and_metadata_panels_say_what_the_file_says() {
    let d = scratch();
    let home = scratch();
    picture(&d.join("a.png"));
    fs::write(d.join("b.txt"), "hello").unwrap();
    let s = Screen::new(vec2(1360.0, 1800.0));
    let mut b = open(&s.ctx, &d, &home);
    settle(&mut b);
    let start = Instant::now();
    while b.files.facts.len() < 2 {
        b.collect_tags();
        assert!(start.elapsed() < WAIT, "headers never read");
        std::thread::sleep(Duration::from_millis(5));
    }
    b.act(Act::Pick(0));
    let t = s.rest(&mut b);
    let mut last = 0.0;
    for name in ["Labels", "Ratings", "File type", "Keywords", "Copyright", "Date created", "Date modified", "Orientation", "Aspect ratio"] {
        let y = t.iter().find(|t| t.text == name && t.at.max.x < 210.0).unwrap_or_else(|| panic!("{name} is missing")).at.min.y;
        assert!(y > last, "{name} is out of order");
        last = y;
    }
    let (name, count) = (t.iter().find(|t| t.text == "PNG image" && t.at.max.x < 210.0).unwrap().at, t.iter().find(|t| t.text == "(1)").unwrap().at);
    assert!((0.0..12.0).contains(&(count.min.x - name.max.x)), "the count follows the name");
    assert!(name.min.x > t.iter().find(|t| t.text == "File type").unwrap().at.min.x + 15.0, "rows are indented");
    for text in ["360 × 240", "360 × 240 pixels", "8 bits per channel", "RGB"] { assert!(t.iter().any(|t| t.text == text), "{text} is missing") }
    assert!(t.iter().filter(|t| t.text == "–").count() >= 6, "unknown camera values are dashes");
    assert!(!t.iter().any(|t| ["Camera", "In inches", "Resolution"].contains(&t.text.as_str())), "unknown details are left out");

    s.click_text(&mut b, "Copyright");
    assert!(s.rest(&mut b).iter().any(|t| t.text == "None here"));
    b.files.filter.toggle(Facet::Orientation, "Landscape");
    b.files.refilter();
    assert_eq!(b.files.shown.len(), 1);
}

/// The clickable things in the background layer: where each is on screen.
fn buttons(s: &Screen, b: &mut Bridge) -> Vec<Rect> {
    s.rest(b);
    s.ctx.viewport(|v| v.prev_pass.widgets.layers().filter(|(l, _)| l.order == egui::Order::Background)
        .flat_map(|(_, w)| w.iter().filter(|w| w.enabled && w.sense.senses_click()).map(|w| w.interact_rect)).filter(|r| r.is_positive()).collect())
}

#[test]
fn everything_fits_at_every_window_size() {
    let (d, home) = (scratch(), scratch());
    for n in ["a.png", "b.png", "c.jpg"] { picture(&d.join(n)) }
    for size in [vec2(820.0, 520.0), vec2(1360.0, 860.0), vec2(1920.0, 1040.0), vec2(3440.0, 1400.0)] {
        let s = Screen::new(size);
        let mut b = open(&s.ctx, &d, &home);
        settle(&mut b);
        b.act(Act::Pick(0));
        for (left, right) in [(true, true), (true, false), (false, true), (false, false)] {
            (b.look.left_open, b.look.right_open) = (left, right);
            let case = format!("{size:?}, left {left}, right {right}");
            let t = s.rest(&mut b);
            let mut needed = vec!["File", "Help", "Name", "Review", "Rename…", "Open in"];
            if left { needed.extend(["Favorites", "Folders", "Collections", "Filter", "All keywords"]) }
            if right { needed.extend(["Preview", "Metadata", "Keywords", "Reject"]) }
            for name in needed {
                let shown = t.iter().any(|t| t.text == name && t.clip.expand(1.0).contains_rect(t.at) && t.at.max.x <= size.x && t.at.max.y <= size.y);
                assert!(shown, "{name} is missing or cut off: {case}");
            }
            assert_eq!((left, right), (t.iter().any(|t| t.text == "Favorites"), t.iter().any(|t| t.text == "Metadata")), "{case}");
            let status = t.iter().find(|t| t.text.starts_with("3 items")).unwrap_or_else(|| panic!("no count: {case}"));
            assert!(status.at.max.y <= size.y);

            // The rows of controls: under the menus, and at the bottom.
            let all = buttons(&s, &mut b);
            let row: Vec<&Rect> = all.iter().filter(|r| (r.min.y > 28.0 && r.max.y < 62.0) || r.min.y > size.y - 38.0).filter(|r| r.width() < 400.0).collect();
            assert!(row.len() > 12, "{case}: {}", row.len());
            for (i, a) in row.iter().enumerate() {
                assert!(a.min.x >= 0.0 && a.max.x <= size.x, "{a:?} is off the window: {case}");
                for b in &row[i + 1..] {
                    let both = a.intersect(**b);
                    assert!(both.width() < 1.0 || both.height() < 1.0, "{a:?} and {b:?} overlap: {case}");
                }
            }
        }
    }
}
