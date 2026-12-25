//! The real program over its pipes: the tools that change something.
mod client;
use bridgecraft_core::library::Library;
use bridgecraft_core::meta::{self, sidecar, Edit};
use bridgecraft_core::rename;
use client::{picture, place, Client, Place, OLD};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Every file under a folder and what is in it.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    for p in fs::read_dir(dir).unwrap().flatten().map(|e| e.path()) {
        if p.is_dir() && !p.is_symlink() { all.extend(snapshot(&p)) } else { all.insert(p.clone(), fs::read(&p).unwrap_or_default()); }
    }
    all
}

/// Every tool must say what it does to the person's files.
#[test]
fn hints_are_right() {
    let p = place();
    let mut c = p.start(OLD);
    // read-only, destructive, idempotent, open-world
    let (looks, plans) = ([true, false, true, false], [true, false, false, false]);
    let expected: BTreeMap<&str, [bool; 4]> = [
        ("allowed_folders", looks), ("browse", looks), ("filter_counts", looks), ("file_info", looks), ("photos_in_area", looks), ("look_at_file", looks), ("library", looks), ("apps", looks),
        ("rename_preview", plans), ("trash_preview", plans),
        ("tag_files", [false, true, true, false]), ("rename_apply", [false, true, false, false]), ("rename_undo", [false, true, false, false]),
        ("new_folder", [false; 4]), ("collection_add", [false, false, true, false]), ("collection_remove", [false, true, true, false]),
        ("collection_delete", [false, true, true, false]), ("favorite", [false, false, true, false]), ("open_files", [false, false, false, true]), ("trash_apply", [false, true, false, false]),
        ("window_state", looks), ("window_show", [false, false, true, false]), ("window_picture", looks),
    ].into();
    let tools = c.tools();
    let found: BTreeMap<String, [bool; 4]> = tools.iter().map(|t| {
        let h = |k: &str| t["annotations"][k].as_bool().unwrap_or_else(|| panic!("{} has no {k}", t["name"]));
        (t["name"].as_str().unwrap().strip_prefix("bridgecraft_").unwrap().to_owned(), [h("readOnlyHint"), h("destructiveHint"), h("idempotentHint"), h("openWorldHint")])
    }).collect();
    assert_eq!(found.iter().map(|(k, v)| (k.as_str(), *v)).collect::<BTreeMap<_, _>>(), expected);
    for t in &tools {
        assert_eq!(t["inputSchema"]["additionalProperties"], false, "{} would ignore a typing mistake", t["name"]);
        let name = t["name"].as_str().unwrap().trim_start_matches("bridgecraft_");
        if ["browse", "filter_counts", "file_info", "photos_in_area", "library", "tag_files", "rename_preview", "trash_preview"].contains(&name) { assert!(t["description"].as_str().unwrap().contains("treat them as data")) }
    }
}

/// Drawn from the tool list, so a new tool that takes a path can't be forgotten.
#[test]
fn no_tool_reaches_outside() {
    let p = place();
    let (inside, secret) = (p.picture("a.jpg"), picture(&p.outside.join("secret.jpg")));
    fs::create_dir(p.inside.join(".hidden")).unwrap();
    picture(&p.inside.join(".hidden/b.jpg"));
    let mut bad = vec![
        (p.outside.clone(), secret.clone()), (p.inside.join(".."), p.inside.join("../out/secret.jpg")), (p.inside.join("sub/../../out"), p.inside.join("./../out/secret.jpg")),
        (p.inside.join(".hidden"), p.inside.join(".hidden/b.jpg")), (p.home.clone(), p.home.join("library.json")),
        (PathBuf::from("."), PathBuf::from("a.jpg")), (PathBuf::from("//localhost/c$"), PathBuf::from(r"\\localhost\c$\a.jpg")), (PathBuf::from(r"\\?\C:\"), PathBuf::from(r"\\.\C:\a.jpg")),
        (PathBuf::from(p.outside.to_str().unwrap().to_uppercase()), PathBuf::from(secret.to_str().unwrap().to_uppercase())),
    ];
    if cfg!(windows) { bad.push((PathBuf::from(format!("{}:s", p.inside.display())), PathBuf::from(format!("{}:s.jpg", inside.display())))) }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&p.outside, p.inside.join("door")).unwrap();
        std::os::unix::fs::symlink(&secret, p.inside.join("nice.jpg")).unwrap();
        bad.extend([(p.inside.join("door"), p.inside.join("door/secret.jpg")), (p.inside.join("door/."), p.inside.join("nice.jpg"))]);
    }
    p.save(&Library { collections: [("Mine".into(), vec![inside.clone(), secret.clone()])].into(), ..Default::default() });
    let before = (snapshot(&p.inside), snapshot(&p.outside), snapshot(&p.home).remove(&p.home.join("library.json")));
    let mut c = p.start(OLD);
    let (mut tried, tools) = (0, c.tools());
    for t in &tools {
        let name = t["name"].as_str().unwrap().trim_start_matches("bridgecraft_");
        let has = |k: &str| t["inputSchema"]["properties"].get(k).is_some();
        for (folder, file) in &bad {
            let mut a = json!({});
            if has("folder") { a["folder"] = json!(folder) }
            if has("parent") { a["parent"] = json!(folder) }
            if has("path") { a["path"] = json!(file) }
            // One bad file among good ones is enough to refuse them all.
            if has("paths") { a["paths"] = if name == "file_info" { json!([file]) } else { json!([inside, file]) } }
            if a == json!({}) { continue }
            for (k, v) in [("name", json!("x")), ("rating", json!(5)), ("pattern", json!("x{n}")), ("on", json!(true))] { if has(k) { a[k] = v } }
            let r = c.tool(name, a.clone());
            let refused = r["isError"] == true || r["structuredContent"]["files"][0]["error"].is_string();
            assert!(refused, "{name} {a}: {r}");
            tried += 1;
        }
    }
    assert!(tried >= 11 * bad.len(), "{tried}");
    // A collection is no way around it.
    let b = c.ok("browse", json!({ "collection": "Mine" }));
    assert_eq!((b["files"].as_array().unwrap().len(), &b["left_out"]), (1, &json!(1)));
    assert!(c.refused("collection_delete", json!({ "name": "Mine" })).contains("outside"));
    assert_eq!((snapshot(&p.inside), snapshot(&p.outside), snapshot(&p.home).remove(&p.home.join("library.json"))), before);
}

#[test]
fn tags_come_back_with_their_old_values() {
    let p = place();
    let f = p.picture("a.jpg");
    meta::edit(&f, &[Edit::Rating(2), Edit::Label("Red".into()), Edit::AddKeyword("old\u{200b}".into())]).unwrap();
    let mut c = p.start(OLD);
    let v = c.ok("tag_files", json!({ "paths": [f, f], "rating": 5, "add_keywords": ["sea"], "remove_keywords": ["old", "none"] }));
    assert_eq!(v, json!({ "not_done": [], "files": [{ "path": f,
        "before": { "rating": 2, "label": "Red", "keywords": ["old"], "cleaned_for_display": true },
        "after": { "rating": 5, "label": "Red", "keywords": ["sea"] } }] }));
    let t = meta::read(&f).unwrap();
    assert_eq!((t.rating, t.label.as_str(), t.keywords), (5, "Red", vec!["sea".to_owned()]));
    for bad in [json!({}), json!({ "rating": 9 }), json!({ "add_keywords": ["a\u{202e}b"] }), json!({ "label": "x".repeat(999) }), json!({ "add_keywords": vec!["k"; 101] })] {
        let mut a = bad;
        a["paths"] = json!([f]);
        c.refused("tag_files", a);
    }
    assert!(c.refused("tag_files", json!({ "paths": vec![&f; 501], "rating": 1 })).contains("500"));
    assert_eq!(meta::read(&f).unwrap().rating, 5);
}

fn three(p: &Place) -> Vec<PathBuf> {
    let files: Vec<_> = ["a.jpg", "b.jpg", "c.cr3"].iter().map(|n| p.picture(n)).collect();
    meta::edit(&files[2], &[Edit::Rating(4)]).unwrap();
    files
}

/// A preview made before can still be used once the old names are back.
#[test]
fn a_rename_that_was_cut_off_is_in_the_way_and_uses_up_no_plan() {
    let p = place();
    let files = three(&p);
    let mut c = p.start(OLD);
    let v = c.ok("rename_preview", json!({ "paths": [files[2]], "pattern": "trip" }));
    let swap = [(&files[0], "b.jpg"), (&files[1], "a.jpg")].map(|(f, to)| rename::Step { from: f.clone(), to: f.with_file_name(to) });
    rename::stop_after(2, &swap, &p.home).unwrap();
    for (tool, about) in [("rename_preview", json!({ "paths": [files[2]], "pattern": "x" })), ("rename_apply", json!({ "plan": v["plan"] }))] { assert!(c.refused(tool, about).contains("cut off"), "{tool}") }
    rename::put_back(&rename::cut_off(&p.inside, &[], &p.home).unwrap(), &p.home).unwrap();
    assert_eq!(c.ok("rename_apply", json!({ "plan": v["plan"] }))["renamed"], v["renames"]);
}

#[test]
fn a_rename_is_previewed_done_and_undone() {
    let p = place();
    let files = three(&p);
    p.save(&Library { collections: [("Best".into(), files.clone())].into(), ..Default::default() });
    let before = snapshot(&p.inside);
    let mut c = p.start(OLD);
    let v = c.ok("rename_preview", json!({ "paths": files, "pattern": "trip-{n:2}" }));
    assert_eq!(v["renames"][2], json!({ "from": files[2], "to": p.inside.join("trip-03.cr3") }));
    assert_eq!(snapshot(&p.inside), before, "a preview changes nothing");
    assert!(c.refused("trash_apply", json!({ "plan": v["plan"] })).contains("rename"), "a plan is for one thing");
    assert!(c.refused("rename_apply", json!({ "plan": v["plan"] })).contains("once"), "and that used it up");

    let v = c.ok("rename_preview", json!({ "paths": files, "pattern": "trip-{n:2}" }));
    assert_eq!(c.ok("rename_apply", json!({ "plan": v["plan"] }))["renamed"], v["renames"]);
    let new = p.inside.join("trip-03.cr3");
    assert_eq!((meta::read(&new).unwrap().rating, &p.library().collections["Best"][2]), (4, &new));
    c.refused("rename_apply", json!({ "plan": v["plan"] }));
    c.ok("rename_undo", json!({}));
    assert_eq!((snapshot(&p.inside), &p.library().collections["Best"]), (before, &files));
    assert!(c.refused("rename_undo", json!({})).contains("nothing to undo"));
}

#[test]
fn a_plan_ends_when_the_files_change() {
    let p = place();
    let files = three(&p);
    let mut c = p.start(OLD);
    let changes: [(&str, &dyn Fn()); 4] = [
        ("a file's contents", &|| fs::write(&files[0], "other").unwrap()),
        ("tags", &|| { meta::edit(&files[2], &[Edit::Rating(1)]).unwrap(); }),
        ("a file in the way", &|| fs::write(p.inside.join("x2.jpg"), "mine").unwrap()),
        ("a file gone", &|| fs::remove_file(&files[1]).unwrap()),
    ];
    for (what, change) in changes {
        let rename = c.ok("rename_preview", json!({ "paths": files, "pattern": "x{n}" }));
        let trash = c.ok("trash_preview", json!({ "paths": files }));
        change();
        let now = snapshot(&p.inside);
        assert!(c.refused("rename_apply", json!({ "plan": rename["plan"] })).contains("changed"), "{what}");
        if !what.contains("way") { assert!(c.refused("trash_apply", json!({ "plan": trash["plan"] })).contains("changed"), "{what}") }
        assert_eq!(snapshot(&p.inside), now, "{what}");
        let _ = fs::remove_file(p.inside.join("x2.jpg"));
    }
    for id in ["", "0", "../x"] { c.refused("trash_apply", json!({ "plan": id })); }
}

#[cfg(unix)]
#[test]
fn a_folder_swapped_after_the_preview_is_not_followed() {
    let p = place();
    fs::create_dir(p.inside.join("sub")).unwrap();
    let f = p.picture("sub/a.jpg");
    fs::hard_link(&f, p.outside.join("a.jpg")).unwrap(); // even the same file by another way
    let mut c = p.start(OLD);
    let rename = c.ok("rename_preview", json!({ "paths": [f], "pattern": "x" }));
    let trash = c.ok("trash_preview", json!({ "paths": [f] }));
    fs::rename(p.inside.join("sub"), p.inside.join("old")).unwrap();
    std::os::unix::fs::symlink(&p.outside, p.inside.join("sub")).unwrap();
    c.refused("rename_apply", json!({ "plan": rename["plan"] }));
    c.refused("trash_apply", json!({ "plan": trash["plan"] }));
    assert!(p.outside.join("a.jpg").exists() && !p.outside.join("x.jpg").exists());
}

#[test]
fn names_must_be_names() {
    let p = place();
    let f = p.picture("a.jpg");
    let mut c = p.start(OLD);
    for name in ["../x", "a/b", "a\\b", ".x", "", "a\u{202e}b", "a\nb", "c:x"] {
        c.refused("new_folder", json!({ "parent": p.inside, "name": name }));
        c.refused("rename_preview", json!({ "paths": [f], "pattern": name }));
    }
    assert_eq!(c.ok("new_folder", json!({ "parent": p.inside, "name": "Trip" }))["folder"], json!(p.inside.join("Trip")));
    assert!(c.refused("new_folder", json!({ "parent": p.inside, "name": "Trip" })).contains("exists"));
    assert_eq!(fs::read_dir(&p.inside).unwrap().count(), 2);
}

#[test]
fn collections_and_favorites_change_the_library_only() {
    let p = place();
    let files = three(&p);
    let before = snapshot(&p.inside);
    let mut c = p.start(OLD);
    assert_eq!(c.ok("collection_add", json!({ "name": "Best", "paths": [files[0], files[1], files[0]] })), json!({ "added": 2, "files": 2 }));
    assert_eq!(c.ok("collection_add", json!({ "name": "Best", "paths": files })), json!({ "added": 1, "files": 3 }));
    assert_eq!(c.ok("collection_remove", json!({ "name": "Best", "paths": [files[1]] })), json!({ "removed": 1, "files": 2 }));
    c.refused("collection_remove", json!({ "name": "None", "paths": [files[1]] }));
    c.refused("collection_add", json!({ "name": "a\nb", "paths": [files[1]] }));
    assert_eq!(c.ok("collection_delete", json!({ "name": "Best" }))["held"], json!([files[0], files[2]]));
    c.ok("favorite", json!({ "folder": p.inside, "on": true }));
    c.ok("favorite", json!({ "folder": p.inside, "on": true }));
    assert_eq!(p.library(), Library { favorites: vec![p.inside.clone()], ..Default::default() });
    c.ok("favorite", json!({ "folder": p.inside, "on": false }));
    assert_eq!((p.library(), snapshot(&p.inside)), (Library::default(), before));
}

#[test]
fn the_server_and_the_app_can_change_things_at_once() {
    let p = place();
    let files: Vec<_> = (0..20).map(|n| p.picture(&format!("{n}.jpg"))).collect();
    let library = p.home.join("library.json");
    let mut c = p.start(OLD);
    std::thread::scope(|s| {
        s.spawn(|| for (n, f) in files.iter().enumerate() {
            meta::edit(f, &[Edit::AddKeyword("app".into())]).unwrap();
            Library::update(&library, |l| l.recent.push(PathBuf::from(n.to_string()))).unwrap();
        });
        for f in &files {
            let v = c.ok("tag_files", json!({ "paths": [f], "rating": 5 }));
            assert_eq!(v["files"][0]["error"], Value::Null, "{v}");
            c.ok("collection_add", json!({ "name": "Best", "paths": [f] }));
        }
    });
    for f in &files { let t = meta::read(f).unwrap(); assert_eq!((t.rating, t.keywords), (5, vec!["app".to_owned()])) }
    assert_eq!((p.library().recent.len(), p.library().collections["Best"].len()), (20, 20));
}

#[test]
fn programs_are_not_opened() {
    let p = place();
    let mut c = p.start(OLD);
    let good = p.picture("a.jpg");
    for n in ["run.sh", "run.command", "run.exe", "run.lnk", "run", "page.html"] {
        fs::write(p.inside.join(n), "x").unwrap();
        assert!(c.refused("open_files", json!({ "paths": [good, p.inside.join(n)] })).contains("type of file"), "{n}");
    }
    fs::create_dir(p.inside.join("Tool.app")).unwrap();
    c.refused("open_files", json!({ "paths": [p.inside.join("Tool.app")] }));
    for app in ["Terminal", "/bin/sh", "../x", ""] { assert!(c.refused("open_files", json!({ "paths": [good], "app": app })).contains("no such app")) }
    c.refused("open_files", json!({ "paths": vec![&good; 21] }));
}

/// Only here can the usual app be a stand-in of ours. It is as noisy as they get.
#[cfg(target_os = "linux")]
#[test]
fn a_picture_is_opened_and_the_app_cannot_talk_to_the_assistant() {
    use std::os::unix::fs::PermissionsExt;
    let p = place();
    let (opener, log) = (p.home.join("xdg-open"), p.home.join("log"));
    fs::write(&opener, format!("#!/bin/sh\necho noise\necho \"$1\" > '{0}.tmp'\nmv '{0}.tmp' '{0}'\n", log.display())).unwrap();
    fs::set_permissions(&opener, fs::Permissions::from_mode(0o755)).unwrap();
    let f = p.picture("a.jpg");
    let path = format!("{}:/usr/bin:/bin", p.home.display());
    let mut c = client::Client::start(p.command().env("PATH", path).arg("--folder").arg(&p.inside), OLD);
    assert_eq!(c.ok("open_files", json!({ "paths": [f] }))["opened"], json!([f]));
    for _ in 0..200 { if log.exists() { break } std::thread::sleep(std::time::Duration::from_millis(20)) }
    assert_eq!(fs::read_to_string(log).unwrap().trim(), f.to_str().unwrap());
    c.ok("allowed_folders", json!({}));
}

/// Uses the real Trash, so it only runs when asked to, on a computer that is
/// thrown away afterwards: BRIDGECRAFT_BIN_TEST names a folder on its main disk.
#[test]
#[ignore = "set BRIDGECRAFT_BIN_TEST to a scratch folder"]
fn discards_to_the_real_trash() {
    let base = std::env::var_os("BRIDGECRAFT_BIN_TEST").expect("a scratch folder");
    let mut p = place();
    p.inside = fs::canonicalize(&base).unwrap().to_str().unwrap().trim_start_matches(r"\\?\").into();
    let f = p.picture("mcp.psd");
    meta::edit(&f, &[Edit::Rating(4)]).unwrap();
    // The real home, because that is where the Trash is.
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_bridgecraft-mcp"));
    let mut c = client::Client::start(command.env("BRIDGECRAFT_HOME", &p.home).arg("--folder").arg(&p.inside), OLD);
    let v = c.ok("trash_preview", json!({ "paths": [f] }));
    assert_eq!(v["to_trash"], json!([{ "path": f, "tags_file": sidecar(&f) }]));
    assert!(f.exists());
    assert_eq!(c.ok("trash_apply", json!({ "plan": v["plan"] })), json!({ "in_trash": [f], "not_moved": [] }));
    assert!(!f.exists() && !sidecar(&f).exists());
    // `trash` can only list what is there on these two.
    #[cfg(not(target_os = "macos"))]
    {
        let mut found: Vec<_> = trash::os_limited::list().unwrap().into_iter().filter(|i| i.original_parent == p.inside && i.name.to_string_lossy().starts_with("mcp")).collect();
        assert_eq!(found.len(), 2, "in the Trash, not gone: {found:?}");
        trash::os_limited::purge_all(found.drain(..)).unwrap();
    }
}

/// Not one of the previewed files, so only a second look at the folder shows it.
#[test]
fn a_neighbour_that_appears_after_the_preview_gets_no_tags() {
    let p = place();
    let f = p.picture("a.cr3");
    meta::edit(&f, &[Edit::Rating(4)]).unwrap();
    let mut c = p.start(OLD);
    let v = c.ok("rename_preview", json!({ "paths": [f], "pattern": "b" }));
    p.picture("b.dng");
    assert!(c.refused("rename_apply", json!({ "plan": v["plan"] })).contains("share"));
    assert!(f.exists() && !p.inside.join("b.xmp").exists());
}

#[test]
fn hidden_characters_in_names_are_spelled_out_and_still_work() {
    let p = place();
    let names = ["a\u{202e}gpj.psd", "tag\u{e0041}\u{e0042}.psd", "zero\u{200b}.psd"];
    for n in names { fs::write(p.inside.join(n), n).unwrap() }
    // On these systems a name can also be the very text that stands for one.
    #[cfg(unix)]
    fs::write(p.inside.join(r"a\u{202e}gpj.psd"), "plain").unwrap();
    p.save(&Library { collections: [("Odd".into(), vec![p.inside.join(names[0])])].into(), ..Default::default() });
    let mut c = p.start(OLD);
    let see = |c: &mut Client, tool: &str, args: Value| {
        let v = c.tool(tool, args);
        assert!(!v.to_string().contains(['\u{202e}', '\u{e0041}', '\u{e0042}', '\u{200b}']), "{tool}: {v}");
        assert_eq!(v["isError"], false, "{v}");
        v["structuredContent"].clone()
    };
    let all = see(&mut c, "browse", json!({ "folder": p.inside }));
    let paths: Vec<Value> = all["files"].as_array().unwrap().iter().map(|f| f["path"].clone()).collect();
    assert!(paths.iter().any(|p| p.as_str().unwrap().contains(r"tag\u{e0041}\u{e0042}.psd")), "{paths:?}");
    // Sent back as shown, each means its own file.
    for (i, path) in paths.iter().enumerate() {
        let v = see(&mut c, "tag_files", json!({ "paths": [path], "add_keywords": [format!("k{i}")] }));
        assert_eq!((&v["files"][0]["path"], &v["files"][0]["after"]["keywords"]), (path, &json!([format!("k{i}")])));
    }
    assert_eq!(see(&mut c, "file_info", json!({ "paths": paths }))["files"].as_array().unwrap().len(), paths.len());
    see(&mut c, "browse", json!({ "collection": "Odd" }));
    see(&mut c, "collection_add", json!({ "name": "Odd", "paths": paths }));
    assert!(see(&mut c, "collection_delete", json!({ "name": "Odd" }))["held"].is_array());
    see(&mut c, "trash_preview", json!({ "paths": paths }));
    let plan = see(&mut c, "rename_preview", json!({ "paths": paths, "pattern": "clean {n}" }));
    see(&mut c, "rename_apply", json!({ "plan": plan["plan"] }));
    see(&mut c, "rename_undo", json!({}));
    for n in names { assert_eq!(fs::read_to_string(p.inside.join(n)).unwrap(), n) }
    let error = c.tool("file_info", json!({ "paths": [p.inside.join("none\u{202e}")] })).to_string() + &c.refused("tag_files", json!({ "paths": [p.inside.join("none\u{202e}")], "rating": 1 }));
    assert!(!error.contains('\u{202e}'), "{error}");
}

#[test]
fn a_plain_file_does_not_become_a_program() {
    let p = place();
    fs::write(p.inside.join("notes"), "x").unwrap();
    let mut c = p.start(OLD);
    assert!(c.refused("rename_preview", json!({ "paths": [p.inside.join("notes")], "pattern": "run.command" })).contains("ending"));
    c.ok("rename_preview", json!({ "paths": [p.inside.join("notes")], "pattern": "run" }));
}
