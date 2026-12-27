//! Tools that only look. Everything they find passes the folder rules again,
//! and everything they say about a file is a field of its own.
use crate::folders::{Folders, OUTSIDE};
use crate::server::{State, PATIENCE};
use crate::text::{self, clean};
use base64::Engine;
use bridgecraft_core::entry::{self, sort, Entry, Kind, SortBy};
use bridgecraft_core::facts::{self, Facts, Named};
use bridgecraft_core::filter::{Facet, Filter};
use bridgecraft_core::geo::Spot;
use bridgecraft_core::icons::Session;
use bridgecraft_core::library::{Library, Place};
use bridgecraft_core::locations::{self, Locations};
use bridgecraft_core::xmp::Tags;
use bridgecraft_core::{files, handoff, meta, pictures};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

/// Not a word about how to turn it on: that is for the person to come up with.
pub const OFF: &str = "photo locations are turned off for assistants";
const PAGE: usize = 200;
const PAGE_BYTES: usize = 256 * 1024;
const MOST_KEYWORDS: usize = 100;
const MOST_INFO: usize = 50;
const MOST_VALUES: usize = 200;
const LARGEST_SIDE: u32 = 1024;
const MOST_PIXELS: u64 = 250_000_000;
const MOST_IMAGE_BYTES: usize = 1024 * 1024;

/// Stops a tool that reads many files before the assistant gives up on it.
pub struct Clock(Instant);
impl Clock {
    pub fn start() -> Clock { Clock(Instant::now()) }
    pub fn is_up(&self) -> bool { self.0.elapsed() > PATIENCE.mul_f32(0.8) }
    fn check(&self) -> Result<(), String> { if self.is_up() { Err("too many files to read in time. Try a smaller folder or fewer filters".into()) } else { Ok(()) } }
}

#[derive(Deserialize, JsonSchema, Clone, Copy, Default)]
#[serde(rename_all = "lowercase")]
pub enum Order { #[default] Name, Size, Modified, Type }

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Where {
    /// Full path of a folder. Give this or `collection`.
    pub folder: Option<String>,
    /// Name of a collection.
    pub collection: Option<String>,
}

/// Which files to list. Values are those that bridgecraft_filter_counts returns.
/// Any value in one list will do; every list that is given must match.
#[derive(Deserialize, JsonSchema, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Wanted {
    /// Part of a file name or keyword.
    pub text: String,
    /// 1 to 5 stars, 0 for unrated, -1 for rejected.
    pub ratings: Vec<i8>,
    /// Label names. An empty text means no label.
    pub labels: Vec<String>,
    /// Such as "PNG image".
    pub types: Vec<String>,
    pub keywords: Vec<String>,
    /// Ask for every keyword, not just one of them.
    pub all_keywords: bool,
    pub copyright: Vec<String>,
    /// Days, like "2026-03-09".
    pub created: Vec<String>,
    /// Days, like "2026-03-09".
    pub modified: Vec<String>,
    /// Landscape, Portrait or Square.
    pub orientation: Vec<String>,
    /// Such as "3:2".
    pub aspect: Vec<String>,
    /// Color modes, such as "RGB", "CMYK" or "Grayscale". "" is a picture whose mode isn't known.
    #[serde(default)]
    pub color_mode: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Browse {
    /// Full path of a folder. Give this or `collection`.
    pub folder: Option<String>,
    /// Name of a collection.
    pub collection: Option<String>,
    #[serde(default)]
    pub filter: Wanted,
    #[serde(default)]
    pub sort: Order,
    #[serde(default)]
    pub descending: bool,
    /// How many to pass over: `next` from the page before.
    #[serde(default)]
    pub skip: usize,
    /// Files on a page, at most 200.
    pub limit: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Paths {
    /// Full paths of files.
    pub paths: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Look {
    /// Full path of a picture.
    pub path: String,
    /// Longest side in pixels, at most 1024.
    pub size: Option<u32>,
}

/// An area on the map, in degrees. North and east are above zero.
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Area {
    /// Full path of a folder. Give this or `collection`.
    pub folder: Option<String>,
    /// Name of a collection.
    pub collection: Option<String>,
    pub south: f64,
    pub north: f64,
    /// May be larger than `east`, for an area across the 180 degree line.
    pub west: f64,
    pub east: f64,
    /// How many to pass over: `next` from the page before.
    #[serde(default)]
    pub skip: usize,
    /// Photos on a page, at most 200.
    pub limit: Option<usize>,
}

impl Area {
    fn check(&self) -> Result<(), String> {
        let ok = [self.south, self.north].iter().all(|v| v.abs() <= 90.0) && [self.west, self.east].iter().all(|v| v.abs() <= 180.0);
        if !ok { return Err("latitude goes from -90 to 90, and longitude from -180 to 180".into()) }
        if self.south > self.north { return Err("south must not be above north".into()) }
        Ok(())
    }

    fn holds(&self, s: Spot) -> bool {
        let across = if self.west <= self.east { s.lon >= self.west && s.lon <= self.east } else { s.lon >= self.west || s.lon <= self.east };
        s.lat >= self.south && s.lat <= self.north && across
    }
}

impl Order {
    pub fn by(self) -> SortBy { match self { Order::Name => SortBy::Name, Order::Size => SortBy::Size, Order::Modified => SortBy::Modified, Order::Type => SortBy::Type } }
}

impl Wanted {
    pub fn filter(&self) -> Filter {
        let mut f = Filter::default();
        (f.text, f.all_keywords) = (self.text.clone(), self.all_keywords);
        let ratings = self.ratings.iter().map(i8::to_string).collect();
        let lists = [(Facet::Rating, &ratings), (Facet::Label, &self.labels), (Facet::Type, &self.types), (Facet::Keyword, &self.keywords), (Facet::Copyright, &self.copyright),
            (Facet::Created, &self.created), (Facet::Modified, &self.modified), (Facet::Orientation, &self.orientation), (Facet::Aspect, &self.aspect), (Facet::Mode, &self.color_mode)];
        for (facet, values) in lists { for v in values { if !f.has(facet, v) { f.toggle(facet, v) } } }
        f
    }
}

/// Nothing here downloads a file: only the person can ask for that, in the app.
pub fn here(path: &Path) -> Result<(), String> {
    if files::is_online_only(path) { Err("it is online only: its contents aren't on this computer, and this server never downloads. The person can download it in BridgeCraft".into()) } else { Ok(()) }
}

/// A file's tags as they may be shown and compared. An unreadable one has none.
fn tags(path: &Path) -> Tags { shown(meta::read(path).unwrap_or_default()) }

fn shown(t: Tags) -> Tags { Tags { rating: t.rating, label: clean(&t.label), keywords: t.keywords.iter().map(|k| clean(k)).collect() } }

/// Without the place, unless that is asked for.
fn shown_facts(path: &Path, place: bool) -> Facts {
    let mut f = if place { facts::read(path) } else { facts::read_without_place(path) };
    for (_, v) in f.camera.iter_mut().chain(&mut f.credits) { *v = clean(v) }
    f
}

pub fn tags_json(stored: Tags) -> Value {
    let t = shown(stored.clone());
    let exact = t == stored;
    let more = t.keywords.len().saturating_sub(MOST_KEYWORDS);
    let mut v = json!({ "rating": t.rating, "label": t.label, "keywords": t.keywords.iter().take(MOST_KEYWORDS).collect::<Vec<_>>() });
    if more > 0 { v["keywords_not_shown"] = more.into() }
    if !exact { v["cleaned_for_display"] = true.into() }
    v
}

fn entry_json(folders: &Folders, e: &Entry) -> Value {
    let mut v = json!({ "path": e.path, "name": clean(&e.name), "type": clean(&e.type_name), "folder": e.kind == Kind::Folder });
    if let Some(m) = e.modified.and_then(entry::moment) { v["modified"] = m.into() }
    if e.kind != Kind::Folder {
        v["bytes"] = e.size.into();
        // Its tags aren't "none" but unknown, so nothing is said about them.
        if e.online_only { v["online_only"] = true.into(); return v }
        let tags = folders.reading(&e.path, meta::read).unwrap_or_else(|| Err(OUTSIDE.into()));
        if let Err(e) = &tags { v["tags_error"] = clean(e).into() }
        v["tags"] = tags_json(tags.unwrap_or_default());
    }
    v
}

fn facts_json(f: &Facts) -> Value {
    let named = |n: &Named| n.iter().map(|(k, v)| (k.to_lowercase(), v.clone().into())).collect::<Map<String, Value>>();
    json!({ "pixels": f.size, "bits": f.bits, "mode": f.mode, "profile": f.profile.as_deref().map(clean), "dpi": f.dpi,
        "taken": f.taken.as_deref().map(clean), "camera": named(&f.camera), "credits": named(&f.credits) })
}

fn spot_json(s: Spot) -> Value { json!({ "latitude": s.lat, "longitude": s.lon }) }

/// Takes items until the reply is long enough. At least one, so there is always progress.
fn page(items: impl Iterator<Item = Value>, most: usize) -> Vec<Value> {
    let (mut out, mut bytes) = (vec![], 0);
    for v in items.take(most) {
        bytes += v.to_string().len();
        if bytes > PAGE_BYTES && !out.is_empty() { break }
        out.push(v);
    }
    out
}

impl State {
    pub fn library(&self) -> Result<Library, String> { Library::load(&self.library_file()) }

    /// The collection someone means: its exact name, or as we showed it.
    pub fn collection(&self, library: &Library, name: &str) -> Result<String, String> {
        if library.collections.contains_key(name) { return Ok(name.into()) }
        let mut same = library.collections.keys().filter(|k| clean(k) == name);
        match (same.next(), same.next()) { (Some(k), None) => Ok(k.clone()), _ => Err("no collection has that name".into()) }
    }

    /// The allowed files in a place, their names made safe to show, and how many were left out.
    fn entries(&self, folder: Option<&str>, collection: Option<&str>) -> Result<(Vec<Entry>, usize), String> {
        let (mut found, left_out) = self.allowed_in(folder, collection)?;
        for e in &mut found { (e.name, e.type_name) = (clean(&e.name), clean(&e.type_name)) }
        Ok((found, left_out))
    }

    fn allowed_in(&self, folder: Option<&str>, collection: Option<&str>) -> Result<(Vec<Entry>, usize), String> {
        let (place, library) = match (folder, collection) {
            (Some(f), None) => (Place::Folder(self.folders.folder(&text::path(f))?), Library::default()),
            (None, Some(c)) => { let l = self.library()?; (Place::Collection(self.collection(&l, c)?), l) }
            _ => return Err("give a folder or a collection, not both".into()),
        };
        // Nothing in a collection is looked at, not even for its size, until it is allowed.
        if let Place::Collection(name) = &place {
            let all = &library.collections[name];
            let ours: Vec<Entry> = all.iter().filter(|p| self.folders.allows(p)).filter_map(|p| entry::load(p)).collect();
            let left_out = all.len() - ours.len();
            return Ok((ours, left_out));
        }
        let mut found = place.source(&library).list(false).map_err(|e| e.to_string())?;
        let all = found.len();
        found.retain(|e| self.folders.allows(&e.path));
        let left_out = all - found.len();
        Ok((found, left_out))
    }

    pub fn browse(&self, a: Browse) -> Result<Value, String> {
        let (mut found, mut left_out) = self.entries(a.folder.as_deref(), a.collection.as_deref())?;
        let (filter, clock) = (a.filter.filter(), Clock::start());
        if !filter.is_reasonable() { return Err("the filter is too long".into()) }
        if !filter.is_empty() {
            let mut kept = vec![];
            for e in found {
                clock.check()?;
                match self.folders.reading(&e.path, |p| (tags(p), shown_facts(p, false))) {
                    Some((t, f)) => if filter.allows(&e, &t, &f) { kept.push(e) },
                    None => left_out += 1,
                }
            }
            found = kept;
        }
        sort(&mut found, a.sort.by(), a.descending);
        let files = page(found.iter().skip(a.skip).map(|e| entry_json(&self.folders, e)), a.limit.unwrap_or(PAGE).clamp(1, PAGE));
        let next = a.skip.saturating_add(files.len());
        let mut v = json!({ "files": files, "total": found.len(), "left_out": left_out });
        if next < found.len() { v["next"] = next.into() }
        Ok(v)
    }

    pub fn filter_counts(&self, a: Where) -> Result<Value, String> {
        let (listed, mut left_out) = self.entries(a.folder.as_deref(), a.collection.as_deref())?;
        let mut found = vec![];
        let (mut all_tags, mut all_facts, clock) = (HashMap::new(), HashMap::new(), Clock::start());
        for e in listed {
            clock.check()?;
            let Some((t, f)) = self.folders.reading(&e.path, |p| (tags(p), shown_facts(p, false))) else { left_out += 1; continue };
            all_tags.insert(e.path.clone(), t);
            all_facts.insert(e.path.clone(), f);
            found.push(e);
        }
        let counts = Filter::default().count(&found, &all_tags, &all_facts);
        let mut v = json!({ "files": found.len(), "left_out": left_out });
        for (facet, values) in counts {
            let list = page(values.iter().map(|(value, files)| json!({ "value": value, "files": files })), MOST_VALUES);
            if list.len() < values.len() { v["values_not_shown"] = (v["values_not_shown"].as_u64().unwrap_or(0) + (values.len() - list.len()) as u64).into() }
            v[format!("{facet:?}").to_lowercase()] = list.into();
        }
        Ok(v)
    }

    pub fn file_info(&self, a: Paths) -> Result<Value, String> {
        at_most(&a.paths, MOST_INFO)?;
        let shared = self.locations_are_shared();
        let files = page(a.paths.iter().map(|p| match self.folders.file(&text::path(p)) {
            Err(e) => json!({ "path": p, "error": e }),
            Ok(path) => self.folders.reading(&path, |path| {
                let mut v = entry::load(path).map_or(Value::Null, |e| entry_json(&self.folders, &e));
                if !files::is_online_only(path) {
                    let f = shown_facts(path, shared);
                    v["facts"] = facts_json(&f);
                    if shared { v["facts"]["location"] = f.spot.map(spot_json).into() }
                }
                v
            }).unwrap_or_else(|| json!({ "path": p, "error": OUTSIDE })),
        }), MOST_INFO);
        let left = a.paths.len() - files.len();
        let mut v = json!({ "files": files, "not_done": left });
        // The same for every file, so that it says nothing about any of them.
        if !shared { v["locations"] = OFF.into(); return Ok(v) }
        self.still_shared()?;
        Ok(v)
    }

    pub fn locations_are_shared(&self) -> bool { locations::read(&self.config) == Locations::Full }
    /// Asked again before an answer leaves, because reading takes a while.
    fn still_shared(&self) -> Result<(), String> { if self.locations_are_shared() { Ok(()) } else { Err(OFF.into()) } }

    pub fn photos_in_area(&self, a: Area) -> Result<Value, String> {
        self.still_shared()?;
        a.check()?;
        let (mut found, mut left_out) = self.entries(a.folder.as_deref(), a.collection.as_deref())?;
        found.retain(|e| e.kind.is_photo());
        sort(&mut found, SortBy::Name, false);
        let (mut there, mut nowhere, mut away, clock) = (vec![], 0, 0, Clock::start());
        for e in &found {
            clock.check()?;
            let Some(f) = self.folders.reading(&e.path, facts::read) else { left_out += 1; continue };
            match f.spot {
                Some(s) => if a.holds(s) { there.push((e, s)) },
                None if e.online_only || e.sidecar_online_only => away += 1,
                None => nowhere += 1,
            }
        }
        let files = page(there.iter().skip(a.skip).map(|(e, s)| json!({ "path": e.path, "name": clean(&e.name), "location": spot_json(*s) })), a.limit.unwrap_or(PAGE).clamp(1, PAGE));
        let next = a.skip.saturating_add(files.len());
        let mut v = json!({ "files": files, "total": there.len(), "photos_without_location": nowhere, "photos_online_only": away, "left_out": left_out });
        if next < there.len() { v["next"] = next.into() }
        self.still_shared()?;
        Ok(v)
    }

    /// A JPEG of the picture, as text.
    pub fn look_at_file(&self, a: Look) -> Result<String, String> {
        let path = self.folders.file(&text::path(&a.path))?;
        if !pictures::can_show(Kind::of(&path)) { return Err("is not a picture".into()) }
        here(&path)?;
        let said = facts::read_without_place(&path).size.map(|[w, h]| w as u64 * h as u64);
        let found = pictures::pixels(&path).map_err(|e| e.to_string())?;
        if said.max(found).is_some_and(|n| n > MOST_PIXELS) { return Err("has too many pixels to open safely".into()) }
        let side = a.size.unwrap_or(LARGEST_SIDE).clamp(16, LARGEST_SIDE);
        // One at a time: a single large picture can need gigabytes. Few can wait here, see `PICTURES`.
        static TURN: Mutex<()> = Mutex::new(());
        let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let picture = pictures::decode(&Session::start(), &path, side).ok_or("can't be shown on this computer")?;
        drop(turn);
        self.folders.again(&path)?;
        picture_text(picture)
    }

    pub fn library_json(&self) -> Result<Value, String> {
        let l = self.library()?;
        let collections = page(l.collections.iter().map(|(name, files)| {
            let here = files.iter().filter(|p| self.folders.allows(p)).count();
            json!({ "name": clean(name), "files": here, "left_out": files.len() - here })
        }), PAGE);
        let ours = |all: &[PathBuf]| {
            let here: Vec<_> = all.iter().filter(|p| self.folders.allows(p)).take(PAGE).collect();
            json!({ "folders": here, "left_out": all.len() - here.len() })
        };
        Ok(json!({ "collections_not_shown": l.collections.len() - collections.len(), "collections": collections, "favorites": ours(&l.favorites), "recent": ours(&l.recent) }))
    }
}

pub fn apps() -> Value { json!({ "apps": handoff::installed().into_iter().map(|a| a.name).collect::<Vec<_>>() }) }

pub fn at_most(paths: &[String], most: usize) -> Result<(), String> {
    if paths.is_empty() { return Err("no files were named".into()) }
    if paths.len() > most { return Err(format!("too many files: {most} at most in one call")) }
    Ok(())
}

/// A picture as it goes into a reply.
pub fn picture_text(picture: image::RgbaImage) -> Result<String, String> {
    pictures::jpeg(picture, MOST_IMAGE_BYTES).map(|b| base64::engine::general_purpose::STANDARD.encode(b))
}
