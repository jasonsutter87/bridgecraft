//! Photoshop droplets in "Open in". A stand-in takes the place of a real one.
#![cfg(target_os = "macos")]
use super::*;

#[test]
fn a_droplet_is_added_once_taken_out_again_and_kept_when_it_moves() {
    let (d, home) = (scratch(), scratch());
    picture(&d.join("a.png"));
    for n in ["Web size.app", "plain"] { fs::create_dir(d.join(n)).unwrap() }
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle_files(&mut b);
    b.apps.clear();
    let pick = |b: &mut Bridge, n: &str| { let i = names(b).iter().position(|x| x.starts_with(n)).unwrap(); b.act(Act::Pick(i)) };
    for n in ["a.png", "plain"] { pick(&mut b, n); assert!(!Command::Droplet.enabled(&b), "{n}"); b.act(Act::Droplet) }
    assert!(b.library.droplets.is_empty());
    pick(&mut b, "Web size");
    assert!(Command::Droplet.enabled(&b));
    b.act(Act::Droplet);
    until(&mut b, "added", |b| b.library.droplets == [d.join("Web size.app")]);
    assert_eq!(b.app_at(0).unwrap().name, "Web size");
    assert!(b.app_at(1).is_none());
    b.library.follow(&[bridgecraft_core::rename::Step { from: d.join("Web size.app"), to: d.join("Small.app") }]);
    assert!(b.app_at(0).is_none(), "one that isn't there can't be started");
    b.library.droplets = vec![d.join("Web size.app")];
    b.act(Act::Droplet);
    until(&mut b, "taken out", |b| b.library.droplets.is_empty());
}
