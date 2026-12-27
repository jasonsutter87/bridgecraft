//! In place of updates: a page is the newest version each time it is loaded.
use crate::act::Act;
use crate::app::Bridge;
use eframe::egui::{self, Ui};
use std::path::PathBuf;

pub struct Source;
pub struct Updates;
impl Updates {     pub fn is_replaced(&self) -> bool { false }
pub fn new(_: &egui::Context, _: PathBuf, _: Source) -> Updates { Updates } }

impl Bridge {
    pub fn look_for_updates(&mut self) {}
    pub fn update_now(&mut self) {}
    pub fn update_by_itself(&mut self, _: bool) {}
    pub fn collect_updates(&mut self) {}
    pub fn report_start(&mut self) {}
    pub fn update_rows(&self, _: &mut Ui, _: &mut [Act]) {}
    pub fn update_button(&self, _: &mut Ui, _: &mut [Act]) {}
    pub fn update_words(&self) -> String { String::new() }
}
