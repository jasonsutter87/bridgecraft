//! Rating, labelling and rotating the selected files, and whether they can be written to now.
use crate::app::Bridge;
use crate::lang::{t, tn};
use bridgecraft_core::entry::Kind;
use bridgecraft_core::meta::{turn::can_turn, Edit};
use std::path::PathBuf;

impl Bridge {
    /// Files that are online only stay as they are: they may have tags we can't see.
    pub fn tag(&mut self, edit: Edit) { for p in self.writable(false, |_| true) { self.tagger.edit(p, edit.clone()) } }

    pub fn turn(&mut self, right: bool) {
        let all = self.files.selection().filter(|e| e.kind != Kind::Folder).count();
        let can = self.files.selection().filter(|e| can_turn(&e.path)).count();
        self.message.clear();
        for p in self.writable(true, can_turn) { self.tagger.turn(p, right) }
        if can < all && self.message.is_empty() { self.message = tn("{n} file left as they were. Only JPEG, PNG, TIFF and RAW photos can be rotated", "{n} files left as they were. Only JPEG, PNG, TIFF and RAW photos can be rotated", all - can) }
    }

    /// The selected files that can be written to now. Says so if some can't.
    fn writable(&mut self, to_rotate: bool, wanted: impl Fn(&std::path::Path) -> bool) -> Vec<PathBuf> {
        if (self.taking_back.putting_back.is_some() || self.moving.is_busy()) && self.still_saving() { return vec![] }
        self.refuse_offline();
        let files: Vec<(PathBuf, bool)> = self.files.selection().filter(|e| !e.offline && e.kind != Kind::Folder && wanted(&e.path)).map(|e| (e.path.clone(), e.online_only || e.sidecar_online_only)).collect();
        let away = files.iter().filter(|f| f.1).count();
        if away > 0 {
            self.message = if to_rotate { tn("{n} file is online only and can't be rotated. Download it first", "{n} files are online only and can't be rotated. Download them first", away) }
                else { tn("{n} file is online only and can't be tagged. Download it first", "{n} files are online only and can't be tagged. Download them first", away) };
        }
        files.into_iter().filter(|f| !f.1).map(|f| f.0).collect()
    }

    /// Files mustn't move while their tags are being saved, nor while they move already.
    pub fn still_saving(&mut self) -> bool {
        if self.taking_back.putting_back.is_some() { self.message = t("The old names are still being put back. Try again in a moment.").into(); return true }
        if self.moving.is_busy() { self.message = t("Files are still being moved. Try again in a moment.").into(); return true }
        let saving = self.tagger.pending > 0;
        if saving { self.message = t("Still saving tags. Try again in a moment.").into() }
        saving
    }
}
