//! The page asks nobody for anything, so it has no street map. The built-in map is all there is.
use crate::lang::t;
use crate::squares::Squares;
use eframe::egui;
use std::path::PathBuf;

/// Never shown here.
pub fn credit() -> (&'static str, &'static str) { ("", "") }
pub fn report() -> (&'static str, &'static str) { ("", "") }

#[derive(Clone, Copy, PartialEq)]
#[allow(dead_code)] // nothing goes wrong with what isn't there
pub enum Trouble { Failed, Refused }

pub struct Web;
pub struct Streets;
impl Streets {
    pub fn new(_: &egui::Context, _: PathBuf, _: Web) -> Streets { Streets }
    pub fn is_on(&self) -> bool { false }
    pub fn turn(&self, _: &egui::Context, _: bool) -> Result<(), String> { Err(t("The street map is only in the desktop app").into()) }
    pub fn squares(&self) -> Option<&mut Squares> { None }
    pub fn rest(&self) {}
    pub fn trouble(&self) -> Option<Trouble> { None }
}
pub fn level(_: f64) -> u8 { 0 }
