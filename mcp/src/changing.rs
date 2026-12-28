//! Tools that change something. One runs at a time, each file is checked again
//! right before it is touched, and renames and the Trash need a preview first.
use crate::opening;
use crate::plans::{Plans, What, CHANGED};
use crate::reading::{at_most, here, tags_json, Clock, Paths};
use crate::server::State;
use crate::text::{self, check, clean};
use bridgecraft_core::library::Library;
use bridgecraft_core::meta::{self, Edit};
use bridgecraft_core::rename::{self, Step};
use bridgecraft_core::discard;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

const MOST_FILES: usize = 500;
const MOST_OPENED: usize = 20;
const MOST_NEW_KEYWORDS: usize = 100;
const LONGEST_NAME: usize = 200;
/// Stop before a reply gets out of hand. The old tags must all be in it.
const REPLY_BYTES: usize = 512 * 1024;

#[derive(Default)]
pub struct Changes { plans: Plans, last_rename: Option<Vec<Step>> }

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TagFiles {
    /// Full paths of files, at most 500.
    pub paths: Vec<String>,
    /// 1 to 5 stars, 0 for unrated, -1 for rejected.
    pub rating: Option<i8>,
    /// A label name. An empty text removes the label.
    pub label: Option<String>,
    #[serde(default)]
    pub add_keywords: Vec<String>,
    #[serde(default)]
    pub remove_keywords: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rename {
    /// Full paths of files, at most 500, in the order they are numbered.
    pub paths: Vec<String>,
    /// The new name without its ending. {name} is the old name, {n} a number, {n:4} a number like 0001,
    /// {num} the number at the end of the old name, {folder} its folder, {ext} its ending, {date} the day it was taken, {date:%Y-%m-%d_%H%M%S} that day
    /// or time in another form, and {camera}, {lens}, {iso}, {rating}, {title} and {creator} what the file says. An empty pattern is refused.
    pub pattern: String,
    /// The first number.
    pub start: Option<usize>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Apply {
    /// The `plan` that the preview returned.
    pub plan: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NewFolder {
    /// Full path of the folder to make it in.
    pub parent: String,
    pub name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CollectionFiles {
    /// The collection's name.
    pub name: String,
    /// Full paths of files, at most 500.
    pub paths: Vec<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CollectionName {
    /// The collection's name.
    pub name: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Favorite {
    /// Full path of a folder.
    pub folder: String,
    /// True to add it, false to take it out.
    pub on: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenFiles {
    /// Full paths of files, at most 20.
    pub paths: Vec<String>,
    /// A name from bridgecraft_apps. Without it, each file's usual app is used.
    pub app: Option<String>,
}

impl State {
    /// Waits for a turn. A crash in an earlier change doesn't end all others.
    pub fn turn(&self) -> MutexGuard<'_, Changes> { Mutex::lock(&self.changes).unwrap_or_else(|e| e.into_inner()) }

    fn files(&self, asked: &[String], most: usize) -> Result<Vec<PathBuf>, String> {
        at_most(asked, most)?;
        let mut seen = HashSet::new();
        let files = asked.iter().map(|p| self.folders.file(&text::path(p)).map_err(|e| format!("{p}: {e}"))).collect::<Result<Vec<_>, _>>()?;
        Ok(files.into_iter().filter(|p| seen.insert(p.clone())).collect())
    }

    pub fn tag_files(&self, a: TagFiles) -> Result<Value, String> {
        let _turn = self.turn();
        let files = self.files(&a.paths, MOST_FILES)?;
        if a.add_keywords.len().max(a.remove_keywords.len()) > MOST_NEW_KEYWORDS { return Err(format!("too many keywords: {MOST_NEW_KEYWORDS} at most in one call")) }
        let mut edits = vec![];
        if let Some(r) = a.rating { if (-1..=5).contains(&r) { edits.push(Edit::Rating(r)) } else { return Err("a rating is from -1 to 5".into()) } }
        if let Some(l) = a.label { if !l.is_empty() { check("the label", &l, LONGEST_NAME)?; } edits.push(Edit::Label(l)) }
        for k in a.add_keywords { check("a keyword", &k, LONGEST_NAME)?; edits.push(Edit::AddKeyword(k)) }
        if edits.is_empty() && a.remove_keywords.is_empty() { return Err("nothing to change was given".into()) }

        let (mut done, mut bytes, clock) = (vec![], 0, Clock::start());
        for f in &files {
            if bytes > REPLY_BYTES || clock.is_up() { break }
            let v = match self.tag(f, &edits, &a.remove_keywords) {
                Ok((old, new)) => json!({ "path": f, "before": tags_json(old), "after": tags_json(new) }),
                Err(e) => json!({ "path": f, "error": clean(&e) }),
            };
            bytes += v.to_string().len();
            done.push(v);
        }
        Ok(json!({ "not_done": files[done.len()..], "files": done }))
    }

    fn tag(&self, file: &Path, edits: &[Edit], remove: &[String]) -> Result<(bridgecraft_core::xmp::Tags, bridgecraft_core::xmp::Tags), String> {
        self.folders.again(file)?;
        here(file)?;
        let mut edits = edits.to_vec();
        // Keywords are named as they were shown, which may differ from what is stored.
        if !remove.is_empty() { edits.extend(meta::read(file)?.keywords.into_iter().filter(|k| remove.contains(&clean(k))).map(Edit::RemoveKeyword)) }
        meta::edit_from(file, &edits)
    }

    pub fn rename_preview(&self, a: Rename) -> Result<Value, String> {
        check("the pattern", &a.pattern, LONGEST_NAME)?;
        if a.pattern.trim().is_empty() { return Err("the pattern is empty".into()) }
        let (files, start) = (self.files(&a.paths, MOST_FILES)?, a.start.unwrap_or(1));
        if start > u32::MAX as usize { return Err("the first number is too large".into()) }
        let steps = rename::plan(&files, &a.pattern, start)?;
        rename::in_the_way(&steps, &self.config)?;
        // A name like "run.command" would turn a plain file into a program.
        if steps.iter().any(|s| s.from.extension().is_none() && s.to.extension().is_some()) { return Err("a file without an ending can't be given one here. Use a pattern without a dot".into()) }
        if steps.iter().all(|s| s.from == s.to) { return Err("no name would change".into()) }
        let shown = steps_json(&steps);
        // Only now: the files may be on a drive that takes long to answer, and nothing else should wait for that.
        Ok(json!({ "plan": self.turn().plans.keep(What::Rename { files, pattern: a.pattern, start, steps }), "renames": shown }))
    }

    pub fn rename_apply(&self, a: Apply) -> Result<Value, String> {
        let mut changes = self.turn();
        // The plan can still be used once the old names are back.
        if let Some(What::Rename { steps, .. }) = changes.plans.get(&a.plan) { rename::in_the_way(steps, &self.config)? }
        let What::Rename { files, pattern, start, steps } = changes.plans.take(&a.plan)? else { return Err("that plan is for the Trash".into()) };
        for f in &files { self.folders.again(f)? }
        // The folder may have changed in ways the files don't show.
        if rename::plan(&files, &pattern, start)? != steps { return Err(CHANGED.into()) }
        let v = self.rename(&steps)?;
        changes.last_rename = Some(steps);
        Ok(v)
    }

    pub fn rename_undo(&self) -> Result<Value, String> {
        let mut changes = self.turn();
        let steps = rename::undo(changes.last_rename.as_ref().ok_or("nothing to undo: no rename was made in this session")?);
        for s in &steps { self.folders.again(&s.from).map_err(|e| format!("{}: {e}", s.from.display()))? }
        let v = self.rename(&steps)?;
        changes.last_rename = None;
        Ok(v)
    }

    fn rename(&self, steps: &[Step]) -> Result<Value, String> {
        // The library may know a file by another path, through a link. Afterwards it couldn't be matched.
        let library = self.library().unwrap_or_default();
        let others = library.favorites.iter().chain(library.collections.values().flatten()).filter_map(|p| {
            let real = self.folders.find(p).ok()?;
            let s = steps.iter().find(|s| s.from == real && s.from != *p)?;
            Some(Step { from: p.clone(), to: p.with_file_name(s.to.file_name()?) })
        });
        let known: Vec<Step> = steps.iter().cloned().chain(others).collect();
        rename::apply(steps, &self.config)?;
        let mut v = json!({ "renamed": steps_json(steps) });
        if let Err(e) = Library::update(&self.library_file(), |l| l.follow(&known)) { v["warning"] = format!("collections could not be updated: {e}").into() }
        if let Err(e) = bridgecraft_core::arranged::follow(steps) { v["warning"] = format!("the person's own order of these files could not be updated: {e}").into() }
        Ok(v)
    }

    pub fn new_folder(&self, a: NewFolder) -> Result<Value, String> {
        let _turn = self.turn();
        check("the name", &a.name, LONGEST_NAME)?;
        let parent = self.folders.folder(&text::path(&a.parent))?;
        Ok(json!({ "folder": rename::new_folder(&parent, a.name.trim())? }))
    }

    fn change_library<T>(&self, change: impl FnOnce(&mut Library) -> Result<T, String>) -> Result<T, String> {
        let mut answer = Err(String::new());
        Library::update(&self.library_file(), |l| answer = change(l))?;
        answer
    }

    pub fn collection_add(&self, a: CollectionFiles) -> Result<Value, String> {
        let _turn = self.turn();
        let files = self.files(&a.paths, MOST_FILES)?;
        self.change_library(|l| {
            let name = match self.collection(l, &a.name) { Ok(n) => n, Err(_) => check("the name", &a.name, LONGEST_NAME)?.trim().to_owned() };
            let added = l.add(&name, &files);
            Ok(json!({ "added": added, "files": l.collections[&name].len() }))
        })
    }

    pub fn collection_remove(&self, a: CollectionFiles) -> Result<Value, String> {
        let _turn = self.turn();
        let files = self.files(&a.paths, MOST_FILES)?;
        self.change_library(|l| {
            let name = self.collection(l, &a.name)?;
            let all = l.collections.entry(name).or_default();
            let before = all.len();
            all.retain(|p| !files.contains(p) && !self.folders.find(p).is_ok_and(|real| files.contains(&real)));
            Ok(json!({ "removed": before - all.len(), "files": all.len() }))
        })
    }

    pub fn collection_delete(&self, a: CollectionName) -> Result<Value, String> {
        let _turn = self.turn();
        self.change_library(|l| {
            let name = self.collection(l, &a.name)?;
            let held = &l.collections[&name];
            if held.len() > MOST_FILES || !held.iter().all(|p| self.folders.allows(p)) { return Err("holds files outside the allowed folders, files that are gone, or more than can be listed. Only the person can delete it, in BridgeCraft".into()) }
            Ok(json!({ "held": l.collections.remove(&name) }))
        })
    }

    pub fn favorite(&self, a: Favorite) -> Result<Value, String> {
        let _turn = self.turn();
        let folder = self.folders.folder(&text::path(&a.folder))?;
        self.change_library(|l| {
            if !a.on { l.favorites.retain(|p| *p != folder) } else if !l.favorites.contains(&folder) { l.favorites.push(folder.clone()) }
            Ok(json!({ "folder": folder, "favorite": a.on }))
        })
    }

    pub fn open_files(&self, a: OpenFiles) -> Result<Value, String> {
        let _turn = self.turn();
        at_most(&a.paths, MOST_OPENED)?;
        Ok(json!({ "opened": opening::open(&self.folders, &a.paths, a.app.as_deref())? }))
    }

    pub fn trash_preview(&self, a: Paths) -> Result<Value, String> {
        let mut changes = self.turn();
        let going = discard::with_sidecars(&self.files(&a.paths, MOST_FILES)?);
        let shown: Vec<_> = going.iter().map(|(f, side)| json!({ "path": f, "tags_file": side })).collect();
        Ok(json!({ "plan": changes.plans.keep(What::Trash(going)), "to_trash": shown }))
    }

    pub fn trash_apply(&self, a: Apply) -> Result<Value, String> {
        let mut changes = self.turn();
        let What::Trash(going) = changes.plans.take(&a.plan)? else { return Err("that plan is for a rename".into()) };
        let files: Vec<PathBuf> = going.iter().map(|g| g.0.clone()).collect();
        for f in &files { self.folders.again(f)? }
        if discard::with_sidecars(&files) != going { return Err(CHANGED.into()) }
        let failed = discard::to_trash(&files).err();
        let (left, gone): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| f.symlink_metadata().is_ok());
        let order = bridgecraft_core::arranged::forget(&gone).err();
        let mut v = json!({ "in_trash": gone, "not_moved": left });
        if let Some(e) = order { v["warning"] = format!("the person's own order of these files could not be updated: {e}").into() }
        if let Some(e) = failed { v["error"] = clean(&e).into() }
        Ok(v)
    }
}

fn steps_json(steps: &[Step]) -> Value {
    steps.iter().filter(|s| s.from != s.to).map(|s| json!({ "from": s.from, "to": s.to })).collect()
}
