//! No assistant can reach a page, so none is ever let in.
use bridgecraft_core::locations::Locations;
use eframe::egui;
use std::io;
use std::path::PathBuf;

pub struct Remote;

impl Remote {
    pub fn new(_: &egui::Context, _: PathBuf) -> Remote { Remote }
    pub fn is_on(&self) -> bool { false }
    pub fn is_posing(&self) -> bool { false }
    pub fn moved_on(&self) {}
    pub fn note_use(&self, _: &egui::Context) {}
    pub fn turn(&self, _: bool) -> io::Result<()> { Err(io::ErrorKind::Unsupported.into()) }
    pub fn locations(&self) -> Locations { Locations::Private }
    pub fn share_locations(&self, _: Locations) -> io::Result<()> { Err(io::ErrorKind::Unsupported.into()) }
}

impl crate::app::Bridge { pub fn answer_assistants(&mut self, _: &egui::Context) {} pub fn guard_pictures(&self, _: &egui::Context) {} }
