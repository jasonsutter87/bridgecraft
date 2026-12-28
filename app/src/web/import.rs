//! In place of importing from another app, since a page can't see its catalog.
use crate::act::Act;
use crate::app::Bridge;
use eframe::egui::Ui;
use std::time::Duration;

#[derive(Default)]
pub struct Import;
impl Import { pub fn is_saving(&self) -> bool { false } }

impl Bridge {
    pub fn ask_import(&mut self) {}
    pub fn leave_import(&mut self) {}
    pub fn look_at_catalog(&mut self) {}
    pub fn import_tags(&mut self) {}
    pub fn take_import(&mut self, _: Duration) {}
    pub fn import_box(&mut self, _: &mut Ui, _: &mut [Act]) {}
}
