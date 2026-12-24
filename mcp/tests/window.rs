//! The window tools, against a stand-in window that answers over the real link.
mod client;
use bridgecraft_core::entry::SortBy;
use bridgecraft_core::filter::{Facet, Filter};
use bridgecraft_core::library::{Library, Place};
use bridgecraft_core::link::{Host, Request, State, View};
use client::{picture, place, OLD};
use serde_json::json;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn state(place: Place, files: &[PathBuf]) -> State {
    State { place, files: files.to_vec(), shown: files.len(), selected: files.to_vec(), current: files.first().cloned(), filter: Filter::default(),
        sort: (SortBy::Name, false), view: View::Thumbnails, on_map: false, review: false, reading: false, used: 1 }
}

/// Shows whatever is in `now`, and does as it is told.
fn window(home: &std::path::Path, now: &Arc<Mutex<State>>) -> Host {
    let now = now.clone();
    Host::open(home, move |r| {
        let mut s = now.lock().unwrap();
        let mut jpeg = vec![];
        match r {
            Request::State => {}
            Request::Show(a) => {
                if let Some(p) = a.place { s.place = p }
                if let Some(f) = a.filter { s.filter = f }
                if let Some(x) = a.sort { s.sort = x }
                if let Some(v) = a.view { s.view = v }
                if let Some(x) = a.select { s.selected = x }
            }
            Request::Picture => image::RgbImage::new(64, 40).write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg).unwrap(),
        }
        Ok((s.clone(), jpeg))
    }).unwrap()
}

#[test]
fn a_window_is_seen_and_steered() {
    let p = place();
    let f = p.picture("a.jpg");
    let mut c = p.start(OLD);
    for t in ["window_state", "window_show", "window_picture"] { assert!(c.refused(t, json!({})).contains("Let assistants use this window")) }
    let now = Arc::new(Mutex::new(state(Place::Folder(p.inside.clone()), std::slice::from_ref(&f))));
    let _w = window(&p.home, &now);
    let s = c.ok("window_state", json!({}));
    assert_eq!((&s["place"]["folder"], &s["selected"], &s["view"]), (&json!(p.inside), &json!([f]), &json!("thumbnails")));
    std::fs::create_dir(p.inside.join("sub")).unwrap();
    let s = c.ok("window_show", json!({ "window": s["window"], "folder": p.inside.join("sub"), "filter": { "ratings": [5] }, "sort": "size", "descending": true, "view": "list", "select": [] }));
    assert_eq!((&s["place"]["folder"], &s["sort"], &s["descending"], &s["view"], &s["selected"]), (&json!(p.inside.join("sub")), &json!("size"), &json!(true), &json!("list"), &json!([])));
    assert!(now.lock().unwrap().filter.has(Facet::Rating, "5"));
    assert_eq!(c.tool("window_picture", json!({}))["content"][0]["mimeType"], "image/jpeg");
    assert!(c.refused("window_state", json!({ "window": "../library.json" })).contains("no such window"));
}

#[test]
fn a_window_that_is_elsewhere_stays_private() {
    let p = place();
    let (f, secret) = (p.picture("a.jpg"), picture(&p.outside.join("secret.jpg")));
    p.save(&Library { collections: [("Mixed".into(), vec![f.clone(), secret.clone()])].into(), ..Default::default() });
    let now = Arc::new(Mutex::new(state(Place::Folder(p.outside.clone()), std::slice::from_ref(&secret))));
    let _w = window(&p.home, &now);
    let mut c = p.start(OLD);
    for place in [Place::Folder(p.outside.clone()), Place::Computer, Place::Collection("Mixed".into())] {
        *now.lock().unwrap() = state(place, &[f.clone(), secret.clone()]);
        for (tool, args) in [("window_state", json!({})), ("window_picture", json!({})), ("window_show", json!({ "view": "list" }))] {
            let why = c.refused(tool, args);
            assert!(why.contains("outside") && !why.contains("secret"), "{why}");
        }
        assert_eq!(now.lock().unwrap().view, View::Thumbnails, "nor is it touched");
    }
    for bad in [json!({ "folder": p.outside }), json!({ "collection": "Mixed" }), json!({ "select": [secret] }), json!({ "folder": p.inside, "select": [secret] })] { c.refused("window_show", bad); }
    assert_eq!(now.lock().unwrap().place, Place::Collection("Mixed".into()));
    // An allowed folder with a link that leads out: its small picture would show.
    *now.lock().unwrap() = state(Place::Folder(p.inside.clone()), &[f, secret]);
    let s = c.ok("window_state", json!({}));
    assert_eq!((s["selected"].as_array().unwrap().len(), &s["selected_not_shown"]), (1, &json!(1)));
    assert!(c.refused("window_picture", json!({})).contains("outside"));
}

#[test]
fn the_window_used_last_is_meant() {
    let p = place();
    let states: Vec<_> = [1, 3, 2].iter().map(|n| { let mut s = state(Place::Folder(p.inside.clone()), &[]); s.used = *n; s.shown = *n as usize; Arc::new(Mutex::new(s)) }).collect();
    let _all: Vec<_> = states.iter().map(|s| window(&p.home, s)).collect();
    let mut c = p.start(OLD);
    let s = c.ok("window_state", json!({}));
    assert_eq!((&s["shown"], s["windows"].as_array().unwrap().len()), (&json!(3), 3));
}
