//! In place of searching by what's in photos, which needs a large download.
use crate::act::Act;
use crate::app::Bridge;
use bridgecraft_core::entry::Stamp;
use eframe::egui::{self, Ui};
use std::path::Path;

pub struct Source;
#[derive(PartialEq)]
pub enum Stage { Off }
impl Source { pub fn real() -> Source { Source } }
pub struct Sight { pub on: bool, pub words: String }
impl Sight {
    pub fn new(_: &egui::Context, _: &Path, _: Source) -> Sight { Sight { on: false, words: String::new() } }
    pub fn tagged(&mut self, _: &Path, _: Stamp, _: Stamp) {}
    pub fn stage(&self) -> Stage { Stage::Off }
    pub fn clear(&mut self) {}
    pub fn hint(&self) -> String { String::new() }
}

impl Bridge {
    pub fn sight_moved(&mut self, _: Vec<bridgecraft_core::catalog::Move>) {}
    pub fn collect_sight(&mut self) {}
    pub fn can_find_similar(&self) -> bool { false }
    pub fn find_similar(&mut self) {}
    pub fn turn_sight(&mut self, _: bool) {}
    pub fn pause_sight(&mut self) {}
    pub fn sight_button(&mut self, _: &mut Ui) {}
    pub fn nothing_like_that(&self) -> Option<String> { None }
    pub fn sight_words(&self) -> Option<String> { None }
    pub fn sight_box(&mut self, _: &mut Ui, _: &mut [Act]) {}
}
