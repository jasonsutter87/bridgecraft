//! Tools that see and steer an open BridgeCraft window, once the person has
//! allowed that in it. A window that shows a place outside the allowed folders
//! stays private: the assistant learns that it is elsewhere, and no more.
use crate::reading::{picture_text, Order, Wanted, OFF};
use crate::server::State;
use crate::text::{self, clean};
use bridgecraft_core::library::Place;
use bridgecraft_core::link::{self, ask, Request, Show, View};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const NONE: &str = "No BridgeCraft window lets assistants in. The person can allow it: open BridgeCraft, then the Window menu, then \"Let assistants use this window\".";
const ELSEWHERE: &str = "the window shows something outside the allowed folders";
const MAP: &str = "the window can't be shown now. Photo locations are turned off for assistants";
const MOST_SELECTED: usize = 500;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Which {
    /// A window's id from bridgecraft_window_state. Without it, the window used last.
    pub window: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Views { Thumbnails, /** One large, with all of them in a row below. */ Filmstrip, Details, List, /** By the day they were taken. */ Timeline }

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WindowShow {
    /// A window's id from bridgecraft_window_state. Without it, the window used last.
    pub window: Option<String>,
    /// Full path of a folder to go to. Give this, `collection` or neither.
    pub folder: Option<String>,
    /// Name of a collection to go to.
    pub collection: Option<String>,
    /// Full paths of files to select, at most 500. An empty list selects nothing.
    pub select: Option<Vec<String>>,
    /// Replaces the window's filter. An empty one shows everything.
    pub filter: Option<Wanted>,
    pub sort: Option<Order>,
    /// Goes with `sort`.
    #[serde(default)]
    pub descending: bool,
    pub view: Option<Views>,
    /// Full-size review of the selected picture.
    pub review: Option<bool>,
}

fn id(window: &Path) -> String { window.file_name().unwrap_or_default().to_string_lossy().into_owned() }

impl State {
    /// The window that is meant, and what it shows.
    fn window(&self, which: Option<&str>) -> Result<(PathBuf, link::State), String> {
        let all = link::windows(&self.config);
        if let Some(asked) = which {
            let w = all.into_iter().find(|w| id(w) == asked).ok_or("there is no such window now")?;
            let state = ask(&w, &Request::State)?.0;
            return Ok((w, state));
        }
        if all.is_empty() { return Err(NONE.into()) }
        let mut why = String::new();
        let answers = all.into_iter().filter_map(|w| match ask(&w, &Request::State) { Ok((s, _)) => Some((w, s)), Err(e) => { why = e; None } });
        answers.max_by_key(|(_, s)| s.used).ok_or(why)
    }

    fn may_see(&self, s: &link::State) -> Result<(), String> {
        let ok = match &s.place {
            Place::Folder(p) => self.folders.folder(p).is_ok(),
            // Which drives there are is nothing an assistant was given, and neither is the catalog.
            Place::Computer | Place::Catalog => false,
            Place::Collection(_) => s.files.iter().all(|f| self.folders.allows(f)),
        };
        if ok { Ok(()) } else { Err(ELSEWHERE.into()) }
    }

    fn state_json(&self, window: &Path, s: &link::State) -> Result<Value, String> {
        self.may_see(s)?;
        // Photos picked on the map were taken in one place, which says something about each.
        let hidden = s.on_map && !self.locations_are_shared();
        let picked = if hidden { &[][..] } else { &s.selected[..] };
        let selected: Vec<_> = picked.iter().filter(|p| self.folders.allows(p)).take(MOST_SELECTED).collect();
        let place = match &s.place { Place::Folder(p) => json!({ "folder": p }), Place::Collection(n) => json!({ "collection": clean(n) }), Place::Computer | Place::Catalog => Value::Null };
        let mut v = json!({
            "window": id(window), "windows": link::windows(&self.config).iter().map(|w| id(w)).collect::<Vec<_>>(),
            "place": place, "files": s.files.len(), "shown": s.shown, "selected": selected, "selected_not_shown": picked.len() - selected.len(),
            "current": s.current.as_ref().filter(|p| !hidden && self.folders.allows(p)), "filter": cleaned(serde_json::to_value(&s.filter).unwrap_or_default()),
            "sort": s.sort.0, "descending": s.sort.1, "view": s.view, "review": s.review, "still_reading_tags": s.reading,
        });
        // Review needs a selected photo, so it says something about that as well.
        if hidden { (v["selection"], v["review"]) = (OFF.into(), Value::Null) }
        Ok(v)
    }

    pub fn window_state(&self, a: Which) -> Result<Value, String> {
        let (w, s) = self.window(a.window.as_deref())?;
        self.state_json(&w, &s)
    }

    pub fn window_show(&self, a: WindowShow) -> Result<Value, String> {
        let place = match (a.folder, a.collection) {
            (None, None) => None,
            (Some(f), None) => Some(Place::Folder(self.folders.folder(&text::path(&f))?)),
            (None, Some(c)) => {
                let library = self.library()?;
                let name = self.collection(&library, &c)?;
                if !library.collections[&name].iter().all(|p| self.folders.allows(p) || !p.exists()) { return Err("that collection holds files outside the allowed folders".into()) }
                Some(Place::Collection(name))
            }
            _ => return Err("give a folder or a collection, not both".into()),
        };
        let select = a.select.map(|all| {
            if all.len() > MOST_SELECTED { return Err(format!("too many files: {MOST_SELECTED} at most")) }
            all.iter().map(|p| self.folders.find(&text::path(p)).map_err(|e| format!("{p}: {e}"))).collect::<Result<Vec<_>, _>>()
        }).transpose()?;
        let (w, now) = self.window(a.window.as_deref())?;
        if place.is_none() { self.may_see(&now)? }
        let show = Show {
            place, select, filter: a.filter.map(|f| f.filter()), sort: a.sort.map(|s| (s.by(), a.descending)), review: a.review,
            view: a.view.map(|v| match v { Views::Thumbnails => View::Thumbnails, Views::Filmstrip => View::Filmstrip, Views::Details => View::Details, Views::List => View::List, Views::Timeline => View::Timeline }),
        };
        let (s, _) = ask(&w, &Request::Show(Box::new(show)))?;
        self.state_json(&w, &s)
    }

    /// A JPEG of the window, as text. What it shows is checked first, and again
    /// for the moment the picture was taken.
    pub fn window_picture(&self, a: Which) -> Result<String, String> {
        let (w, before) = self.window(a.window.as_deref())?;
        self.may_be_pictured(&before)?;
        let (then, picture) = ask(&w, &Request::Picture)?;
        self.may_be_pictured(&then)?;
        picture_text(image::load_from_memory(&picture).map_err(|_| "the window sent no picture")?.to_rgba8())
    }

    /// A picture also shows files that are only links to somewhere else.
    fn may_be_pictured(&self, s: &link::State) -> Result<(), String> {
        self.may_see(s)?;
        if s.on_map && !self.locations_are_shared() { return Err(MAP.into()) }
        if s.files.iter().all(|f| self.folders.allows(f)) { Ok(()) } else { Err(ELSEWHERE.into()) }
    }
}

fn cleaned(v: Value) -> Value {
    match v {
        Value::String(s) => clean(&s).into(),
        Value::Array(a) => a.into_iter().map(cleaned).collect(),
        Value::Object(o) => o.into_iter().map(|(k, v)| (k, cleaned(v))).collect(),
        v => v,
    }
}
