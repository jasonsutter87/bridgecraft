//! Showing only the files of one folder, when those of several are in view: all of a drive, a
//! collection or the catalog. This isn't one of the filter's facets, because assistants are told
//! about those, and the names of folders are not for them.
use crate::app::Bridge;
use crate::filters::MOST_ROWS;
use crate::lang::{t, tn};
use crate::text::file_name;
use crate::widgets::outlined;
use bridgecraft_core::entry::{natural, Entry, Kind};
use eframe::egui::{self, RichText, Ui};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The folder that was chosen, and those that can be chosen next.
#[derive(Default)]
pub struct OnlyIn {
    chosen: Option<PathBuf>,
    /// The folder that all files are in, however deep.
    base: PathBuf,
    /// The folders right inside the chosen one, or the base, each with how many files are in it and further in.
    pub rows: Vec<(PathBuf, usize)>,
}

/// The folder that has both in it.
fn shared(a: &Path, b: &Path) -> PathBuf { a.components().zip(b.components()).take_while(|(a, b)| a == b).map(|(a, _)| a).collect() }

impl OnlyIn {
    pub fn is_on(&self) -> bool { self.chosen.is_some() }
    pub fn clear(&mut self) { self.chosen = None }
    pub fn allows(&self, e: &Entry) -> bool { self.chosen.as_ref().is_none_or(|f| e.path.parent().is_some_and(|p| p.starts_with(f))) }
    /// Goes into a folder, or back to the one around it from the one that is chosen.
    pub fn choose(&mut self, p: &Path) {
        let up = self.chosen.as_deref() == Some(p);
        self.chosen = if up { p.parent().filter(|up| *up != self.base && up.starts_with(&self.base)).map(Path::to_path_buf) } else { Some(p.into()) };
    }

    /// Finds the folders there are.
    pub fn count(&mut self, all: &[Entry]) {
        let mut folders: HashMap<&Path, usize> = HashMap::new();
        for p in all.iter().filter(|e| e.kind != Kind::Folder).filter_map(|e| e.path.parent()) { *folders.entry(p).or_default() += 1 }
        self.base = folders.keys().map(|p| p.to_path_buf()).reduce(|a, b| shared(&a, &b)).unwrap_or_default();
        // Its files may all be gone by now.
        if self.chosen.as_ref().is_some_and(|c| !folders.keys().any(|p| p.starts_with(c))) { self.chosen = None }
        let at = self.chosen.as_ref().unwrap_or(&self.base);
        let mut rows: HashMap<PathBuf, usize> = HashMap::new();
        for (p, n) in folders { if let Some(next) = p.strip_prefix(at).ok().and_then(|rest| rest.components().next()) { *rows.entry(at.join(next)).or_default() += n } }
        self.rows = rows.into_iter().collect();
        self.rows.sort_by(|a, b| natural(&file_name(&a.0), &file_name(&b.0)));
    }
}

impl Bridge {
    /// The folders in the Filter tab. Nothing when all files are in one.
    pub fn folder_filter(&mut self, ui: &mut Ui) {
        // A picture of the window for an assistant doesn't name them either.
        if self.files.only_in.rows.is_empty() && !self.files.only_in.is_on() || self.remote.is_posing() { return }
        let mut go = None;
        egui::CollapsingHeader::new(RichText::new(t("Folders")).strong()).id_salt("filter folders").default_open(true).show_unindented(ui, |ui| ui.indent("folders", |ui| {
            let only = &self.files.only_in;
            let mut row = |ui: &mut Ui, p: &Path, mut on: bool, words: String| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                if outlined(ui, |ui| ui.checkbox(&mut on, RichText::new(words).size(13.0))).on_hover_text(p.display().to_string()).changed() { go = Some(p.to_path_buf()) }
            };
            if let Some(c) = &only.chosen { row(ui, c, true, file_name(c)) }
            for (p, n) in only.rows.iter().take(MOST_ROWS) { row(ui, p, false, format!("{} ({n})", file_name(p))) }
            if only.rows.len() > MOST_ROWS { ui.weak(tn("{n} in all. Search to find others.", "{n} in all. Search to find others.", only.rows.len())); }
        }));
        ui.separator();
        if let Some(p) = go { self.files.only_in.choose(&p); self.files.refilter() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(all: &[&str]) -> Vec<Entry> { all.iter().map(|p| Entry { kind: Kind::Image, ..bridgecraft_core::catalog::offline_folder(Path::new("/x").join(p)) }).collect() }
    fn rows(o: &OnlyIn) -> Vec<(String, usize)> { o.rows.iter().map(|(p, n)| (file_name(p), *n)).collect() }

    #[test]
    fn folders_can_be_gone_into_and_left_again() {
        let all = files(&["photos/a/1.jpg", "photos/a/deep/2.jpg", "photos/b10/3.jpg", "photos/b9/4.jpg", "photos/5.jpg"]);
        let mut o = OnlyIn::default();
        o.count(&all);
        assert_eq!(rows(&o), [("a".into(), 2), ("b9".into(), 1), ("b10".into(), 1)]);
        assert!(all.iter().all(|e| o.allows(e)) && !o.is_on());
        let a = Path::new("/x/photos/a");
        o.choose(a);
        o.count(&all);
        assert_eq!((rows(&o), all.iter().filter(|e| o.allows(e)).count()), (vec![("deep".into(), 1)], 2));
        o.choose(&a.join("deep"));
        o.count(&all);
        assert_eq!((rows(&o), all.iter().filter(|e| o.allows(e)).count()), (vec![], 1));
        o.choose(&a.join("deep"));
        assert_eq!(o.chosen.as_deref(), Some(a), "one step back");
        o.choose(a);
        assert!(!o.is_on());
        // One whose files are gone doesn't hide all the others.
        o.choose(a);
        o.count(&all[2..]);
        assert!(!o.is_on());
    }

    #[test]
    fn files_of_one_folder_need_no_such_filter() {
        let mut o = OnlyIn::default();
        o.count(&files(&["a/1.jpg", "a/2.jpg"]));
        assert!(o.rows.is_empty());
        o.count(&[]);
        assert!(o.rows.is_empty());
    }
}
