//! Where photos were taken: nothing at all while that is private, and all of it
//! once the person says so. All places are made up.
mod client;
use bridgecraft_core::entry::SortBy;
use bridgecraft_core::filter::Filter;
use bridgecraft_core::library::{Library, Place};
use bridgecraft_core::link::{Host, State, View};
use bridgecraft_core::locations::{write, Locations};
use client::{picture, place, Client, OLD};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const OFF: &str = "photo locations are turned off";
const LAT: &str = "12.3456";
const LON: &str = "65.4321";

/// A photo with a place in its XMP.
fn photo_at(p: &Path, lat: f64, lon: f64) -> PathBuf {
    picture(p);
    let jpeg = fs::read(p).unwrap();
    let side = |v: f64, plus, minus| format!("{:.7}{}", v.abs(), if v < 0.0 { minus } else { plus });
    let xmp = format!("http://ns.adobe.com/xap/1.0/\0<r:RDF xmlns:r=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><r:Description xmlns:e=\"http://ns.adobe.com/exif/1.0/\" e:GPSLatitude=\"{}\" e:GPSLongitude=\"{}\"/></r:RDF>", side(lat, 'N', 'S'), side(lon, 'E', 'W'));
    fs::write(p, [&jpeg[..2], &[0xFF, 0xE1], &(xmp.len() as u16 + 2).to_be_bytes(), xmp.as_bytes(), &jpeg[2..]].concat()).unwrap();
    p.into()
}

/// a and b at one place, c across the 180 degree line, and one that doesn't say.
fn photos(p: &client::Place) -> [PathBuf; 4] {
    let at = |n: &str, lat, lon| photo_at(&p.inside.join(n), lat, lon);
    [at("a.jpg", 12.3456, 65.4321), at("b.jpg", 12.3456, 65.4321), at("c.jpg", -17.5, -179.5), p.picture("none.jpg")]
}
fn around(p: &client::Place) -> Value { json!({ "folder": p.inside, "south": 12, "north": 13, "west": 65, "east": 66 }) }
fn names(v: &Value) -> Vec<&str> { v["files"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect() }

/// Every tool that says anything about files, as text.
fn everything(c: &mut Client, p: &client::Place, f: &[PathBuf]) -> Vec<String> {
    [("browse", json!({ "folder": p.inside })), ("browse", json!({ "folder": p.inside, "filter": { "text": "12.3" } })), ("filter_counts", json!({ "folder": p.inside })), ("file_info", json!({ "paths": f })),
        ("photos_in_area", around(p)), ("photos_in_area", json!({ "folder": p.inside, "south": 99, "north": 0, "west": 0, "east": 0 })), ("photos_in_area", json!({ "folder": p.outside, "south": 0, "north": 1, "west": 0, "east": 1 })),
        ("library", json!({})), ("tag_files", json!({ "paths": f, "rating": 3 })), ("window_state", json!({}))].into_iter().map(|(t, a)| c.tool(t, a).to_string()).collect()
}

#[test]
fn private_means_nothing_at_all() {
    let p = place();
    let f = photos(&p);
    let setting = p.home.join("assistants-locations");
    let mut c = p.start(OLD);
    for bad in [None, Some(&b""[..]), Some(b"private\n"), Some(b"FULL"), Some(b"full\n\0"), Some(&[0xFF; 9000])] {
        match bad { Some(b) => fs::write(&setting, b).unwrap(), None => assert!(!setting.exists()) }
        for said in everything(&mut c, &p, &f) {
            for word in ["12.3", "65.4", "17.5", "179.5", "latitude", "\"location\"", "without_location"] { assert!(!said.contains(word), "{word} in {said}") }
        }
        // The same answer whatever is asked, so that nothing can be worked out from it.
        let why: Vec<_> = [around(&p), json!({ "folder": p.inside, "south": 1, "north": 2, "west": 1, "east": 2 }), json!({ "folder": p.outside, "south": 1, "north": 2, "west": 1, "east": 2 })].into_iter().map(|a| c.refused("photos_in_area", a)).collect();
        assert!(why.iter().all(|w| w.contains(OFF) && *w == why[0]), "{why:?}");
        // Nor does one photo look different from another.
        let i = c.ok("file_info", json!({ "paths": f }));
        let fields = |v: &Value| v["facts"].as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        let all = i["files"].as_array().unwrap();
        assert!(i["locations"].as_str().unwrap().contains(OFF) && all.iter().all(|f| fields(f) == fields(&all[0])));
        // Unlike a tool that doesn't exist, a filter by place is refused by name.
        assert!(c.ask("tools/call", json!({ "name": "bridgecraft_browse", "arguments": { "folder": p.inside, "filter": { "location": "x" } } })).to_string().contains("rror"));
    }
}

#[test]
fn full_gives_places_and_finds_by_area() {
    let p = place();
    let f = photos(&p);
    let secret = photo_at(&p.outside.join("secret.jpg"), 12.3456, 65.4321);
    p.save(&Library { collections: [("Mixed".into(), vec![f[0].clone(), secret.clone()])].into(), ..Default::default() });
    write(&p.home, Locations::Full).unwrap();
    let mut c = p.start(OLD);
    let i = c.ok("file_info", json!({ "paths": [f[0], f[3], secret] }));
    assert_eq!((&i["files"][0]["facts"]["location"], &i["files"][1]["facts"]["location"]), (&json!({ "latitude": 12.3456, "longitude": 65.4321 }), &Value::Null));
    assert!(i["files"][2]["error"].is_string() && i["locations"].is_null());

    let v = c.ok("photos_in_area", around(&p));
    assert_eq!((names(&v), &v["total"], &v["photos_without_location"], &v["next"]), (vec!["a.jpg", "b.jpg"], &json!(2), &json!(1), &Value::Null));
    assert_eq!(v["files"][0]["location"]["longitude"], 65.4321);
    // Pages, the 180 degree line, and the whole world.
    let mut ask = around(&p);
    ask["limit"] = json!(1);
    assert_eq!(c.ok("photos_in_area", ask.clone())["next"], 1);
    ask["skip"] = json!(1);
    assert_eq!(names(&c.ok("photos_in_area", ask)), ["b.jpg"]);
    assert_eq!(names(&c.ok("photos_in_area", json!({ "folder": p.inside, "south": -20, "north": 0, "west": 179, "east": -179 }))), ["c.jpg"]);
    assert_eq!(names(&c.ok("photos_in_area", json!({ "folder": p.inside, "south": -20, "north": 0, "west": -179, "east": 179 }))), [""; 0]);
    assert_eq!(c.ok("photos_in_area", json!({ "folder": p.inside, "south": -90, "north": 90, "west": -180, "east": 180 }))["total"], 3);
    for bad in [json!({ "south": 1, "north": 0, "west": 0, "east": 1 }), json!({ "south": -91, "north": 0, "west": 0, "east": 1 }), json!({ "south": 0, "north": 1, "west": 0, "east": 181 })] {
        let mut a = bad;
        a["folder"] = json!(p.inside);
        c.refused("photos_in_area", a);
    }
    // The folder rules hold here too.
    let mut out = around(&p);
    out["folder"] = json!(p.outside);
    assert!(!c.refused("photos_in_area", out).contains("secret"));
    let v = c.ok("photos_in_area", json!({ "collection": "Mixed", "south": 12, "north": 13, "west": 65, "east": 66 }));
    assert_eq!((names(&v), &v["left_out"]), (vec!["a.jpg"], &json!(1)));
}

#[test]
fn a_running_server_follows_the_choice_both_ways() {
    let p = place();
    let f = photos(&p);
    let mut c = p.start(OLD);
    for _ in 0..2 {
        c.refused("photos_in_area", around(&p));
        write(&p.home, Locations::Full).unwrap();
        assert_eq!(c.ok("photos_in_area", around(&p))["total"], 2);
        assert!(c.ok("file_info", json!({ "paths": [f[0]] })).to_string().contains(LAT));
        write(&p.home, Locations::Private).unwrap();
        assert!(!c.ok("file_info", json!({ "paths": [f[0]] })).to_string().contains(LON));
    }
}

#[test]
fn a_picture_never_carries_where_it_was_taken() {
    use base64::Engine;
    let p = place();
    let f = photos(&p);
    assert!(fs::read(&f[0]).unwrap().windows(12).any(|w| w == b"GPSLatitude="));
    let mut c = p.start(OLD);
    for l in [Locations::Private, Locations::Full] {
        write(&p.home, l).unwrap();
        let v = c.tool("look_at_file", json!({ "path": f[0] }));
        let jpeg = base64::engine::general_purpose::STANDARD.decode(v["content"][0]["data"].as_str().unwrap()).unwrap();
        assert!(image::load_from_memory(&jpeg).is_ok());
        for part in [&b"Exif"[..], b"GPS", b"http", b"<r:", b"Photoshop"] { assert!(!jpeg.windows(part.len()).any(|w| w == part), "{l:?}") }
        // Only what a JPEG needs: no application data but its own header, and no comments.
        let mut at = 2;
        while jpeg[at + 1] != 0xDA { assert!(matches!(jpeg[at + 1], 0xE0 | 0xDB | 0xC0..=0xC4 | 0xDD), "{:#x}", jpeg[at + 1]); at += 2 + usize::from(u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]])); }
        assert!(!v.to_string().contains(LAT));
    }
}

#[test]
fn a_window_with_the_map_gives_nothing_away() {
    let p = place();
    let f = photos(&p);
    let state = State { place: Place::Folder(p.inside.clone()), files: f.to_vec(), shown: 4, selected: f[..2].to_vec(), current: Some(f[0].clone()), filter: Filter::default(),
        sort: (SortBy::Name, false), view: View::Map, on_map: true, review: true, reading: false, used: 1 };
    let now = Arc::new(Mutex::new(state));
    let seen = now.clone();
    // A window that would give its picture to anyone.
    let _w = Host::open(&p.home, move |_| {
        let mut jpeg = vec![];
        image::RgbImage::new(64, 40).write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg).unwrap();
        Ok((seen.lock().unwrap().clone(), jpeg))
    }).unwrap();
    let mut c = p.start(OLD);
    for view in [View::Map, View::List] {
        now.lock().unwrap().view = view;
        write(&p.home, Locations::Private).unwrap();
        for tool in ["window_state", "window_show"] {
            let s = c.ok(tool, json!({}));
            assert!(s["selected"] == json!([]) && s["current"].is_null() && s["selected_not_shown"] == 0 && s["review"].is_null() && s["selection"].as_str().unwrap().contains(OFF) && !s.to_string().contains("a.jpg"), "{s}");
        }
        assert!(c.refused("window_picture", json!({})).contains("turned off"));
        write(&p.home, Locations::Full).unwrap();
        assert_eq!(c.ok("window_state", json!({}))["selected"].as_array().unwrap().len(), 2);
        assert_eq!(c.tool("window_picture", json!({}))["isError"], false);
    }
}

#[test]
fn only_a_person_can_change_it_and_nobody_is_nudged() {
    let p = place();
    write(&p.home, Locations::Private).unwrap();
    let mut c = p.start(OLD);
    let tools = c.tools();
    let area = tools.iter().find(|t| t["name"] == "bridgecraft_photos_in_area").unwrap();
    assert_eq!(area["annotations"]["readOnlyHint"], true);
    for t in &tools {
        let said = t.to_string().to_lowercase();
        for word in ["turn on", "enable", "window menu", "ask the person to", "assistants-locations"] { assert!(!said.contains(word), "{word} in {said}") }
    }
    // The setting lies in BridgeCraft's own folder, which no tool may touch, whatever is allowed.
    let mut wide = Client::start(p.command().arg("--any-path").arg("--folder").arg(p.home.parent().unwrap()), OLD);
    let file = p.home.join("assistants-locations");
    p.picture("full.jpg");
    let own = "assistants-locations";
    for (tool, a) in [("new_folder", json!({ "parent": p.home, "name": own })), ("new_folder", json!({ "parent": p.inside, "name": format!("../home/{own}") })),
        ("rename_preview", json!({ "paths": [p.inside.join("full.jpg")], "pattern": format!("../home/{own}") })), ("trash_preview", json!({ "paths": [file] })), ("open_files", json!({ "paths": [file] }))] {
        // Refused, and not for a mistake in the question.
        let why = wide.tool(tool, a).to_string();
        assert!(!why.contains("unknown field") && !why.contains("missing field") && !why.contains("\"plan\""), "{tool}: {why}");
        assert!(!file.exists());
    }
    // And nothing in the server's code writes it.
    for f in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("src")).unwrap().flatten() {
        let text = fs::read_to_string(f.path()).unwrap();
        assert!(!text.contains("locations::write") && !text.contains("assistants-locations"), "{}", f.path().display());
    }
}
