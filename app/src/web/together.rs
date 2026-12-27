//! A page has nobody to review with: it can't start a room or join one.
use crate::act::Act;
use crate::app::Bridge;
use eframe::egui::{self, Ui};

pub struct Together;
impl Together { pub fn new() -> Together { Together } }

impl Bridge {
    pub fn in_room(&self) -> bool { false }
    pub fn start_room(&mut self) {}
    pub fn join_room(&mut self) {}
    pub fn leave_room(&mut self, _: bool) {}
    pub fn save_room_stars(&mut self) {}
    pub fn say_goodbye(&mut self) {}
    pub fn has_unsaved_stars(&self) -> bool { false }
    pub fn ask_about_stars(&mut self) {}
    pub fn collect_room(&mut self) {}
    pub fn room_keys(&mut self, _: &egui::Context, _: &mut [Act]) {}
    pub fn room_screen(&mut self, _: &mut Ui, _: &mut [Act]) {}
    pub fn together_box(&mut self, _: &mut Ui, _: &mut [Act]) {}
    pub fn leave_room_box(&self, _: &mut Ui, _: &mut [Act]) {}
}
