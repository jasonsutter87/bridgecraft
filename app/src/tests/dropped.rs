//! Folders and files dragged in from other apps.
use super::*;
use std::sync::Arc;

#[derive(Debug)]
struct Item(PathBuf);
impl egui::DroppedFile for Item {
    fn path(&self) -> &Path { &self.0 }
    fn bytes(&self) -> Result<Vec<u8>, String> { panic!("only where it is matters") }
}
pub fn frame(s: &Screen, b: &mut Bridge, held: &[&Path], dropped: &[&Path]) -> Vec<String> {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), s.size)),
        hovered_files: held.iter().map(|p| egui::HoveredFile { path: Some(p.to_path_buf()), ..Default::default() }).collect(),
        dropped_files: dropped.iter().map(|p| Arc::new(Item(p.to_path_buf())) as Arc<dyn egui::DroppedFile + Send + Sync>).collect(),
        ..Default::default()
    };
    let mut out = s.ctx.run_ui(input, |ui| b.frame(ui));
    out.textures_delta.clear();
    out.shapes.iter().filter_map(|c| if let egui::Shape::Text(t) = &c.shape { Some(t.galley.text().to_owned()) } else { None }).collect()
}
fn place(b: &Bridge) -> &Path { match &b.history.place { Place::Folder(p) => p, p => panic!("{p:?}") } }
fn desk() -> (Scratch, Scratch, Scratch, Screen, Bridge) {
    let (here, there, home) = (scratch(), scratch(), scratch());
    picture(&here.join("here.png"));
    for n in ["a.png", "b.png", "c.png"] { picture(&there.join(n)) }
    fs::create_dir(there.join("inside")).unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let b = open(&s.ctx, &here, &home);
    (here, there, home, s, b)
}

#[test]
fn a_folder_opens_and_one_can_go_back() {
    let (here, there, _home, s, mut b) = desk();
    assert!(frame(&s, &mut b, &[&there], &[]).iter().any(|t| t == "Drop to open"));
    assert_eq!(place(&b), &**here, "not before it is let go");
    assert!(!frame(&s, &mut b, &[], &[]).iter().any(|t| t == "Drop to open"));
    // Among files, the folder is what opens.
    frame(&s, &mut b, &[], &[&here.join("here.png"), &there]);
    assert_eq!((place(&b), names(&b), picked(&b).len()), (&**there, vec!["inside", "a.png", "b.png", "c.png"], 0));
    b.act(Act::Back);
    assert_eq!(place(&b), &**here);
}

#[test]
fn photos_are_selected_in_their_folder() {
    let (here, there, _home, s, mut b) = desk();
    frame(&s, &mut b, &[], &[&there.join("c.png"), &there.join("a.png"), &here.join("here.png")]);
    assert_eq!((place(&b), picked(&b)), (&**there, vec!["a.png", "c.png"]));
    // Also when that folder is open already, and from full size.
    b.act(Act::Review(true));
    frame(&s, &mut b, &[], &[&there.join("b.png")]);
    assert_eq!((place(&b), picked(&b), b.review), (&**there, vec!["b.png"], false));
}

#[test]
fn a_slow_folder_selects_them_once_it_is_there_unless_one_has_left() {
    let (here, there, _home, s, mut b) = desk();
    b.patience.files = Duration::ZERO;
    frame(&s, &mut b, &[], &[&there.join("b.png")]);
    until(&mut b, "it is selected", |b| picked(b) == ["b.png"]);
    b.act(Act::Back);
    b.open.to_pick = vec![here.join("here.png")];
    b.act(Act::Forward);
    until(&mut b, "it is open", |b| b.open.opening.is_none());
    assert!(b.open.to_pick.is_empty() && picked(&b).is_empty() && b.message.is_empty());
}

#[test]
fn nothing_moves_behind_a_dialog_or_for_what_is_gone_or_hidden() {
    let (here, there, _home, s, mut b) = desk();
    b.act(Act::Ask(Dialog::NewFolder));
    assert!(!frame(&s, &mut b, &[&there], &[]).iter().any(|t| t == "Drop to open"));
    frame(&s, &mut b, &[], &[&there]);
    assert_eq!(place(&b), &**here);
    b.act(Act::Ask(Dialog::None));
    frame(&s, &mut b, &[], &[&there.join("gone.png")]);
    assert_eq!((place(&b), b.message.as_str()), (&**here, "What you dropped can't be opened now"));
    picture(&there.join(".hidden.png"));
    frame(&s, &mut b, &[], &[&there.join(".hidden.png")]);
    assert_eq!((place(&b), b.message.as_str()), (&**there, "What you dropped is in this folder, but isn't shown now"));
}
