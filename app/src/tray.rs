//! Staying in the tray of Windows when the window is closed, and starting there at login. Both are
//! off until someone turns them on, under Window.
use crate::app::Bridge;
use crate::lang::t;
use crate::tr;
use bridgecraft_core::tray::{Icon, Said};
use bridgecraft_core::{at_login, disk, fsutil};
use eframe::egui::{self, ViewportCommand};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Only Windows has a tray that every computer shows. Tests have one without an icon.
pub const THERE: bool = cfg!(any(windows, test));

pub struct Tray {
    /// There if it is on.
    file: PathBuf,
    on: bool,
    icon: Option<Icon>,
    pub said: Arc<Mutex<Option<Said>>>,
    pub hidden: bool,
    /// Someone chose Quit, so the window doesn't only hide.
    leaving: bool,
}

impl Tray {
    pub fn new(ctx: &egui::Context, config: &Path) -> Tray {
        let file = config.join("stay-in-tray");
        let mut t = Tray { on: THERE && disk::is_file(&file), file, icon: None, said: Default::default(), hidden: false, leaving: false };
        t.show_icon(ctx);
        t
    }

    /// Also after a change of language.
    pub fn show_icon(&mut self, ctx: &egui::Context) {
        if cfg!(test) { return }
        // The old one first, because there is one at a time.
        self.icon = None;
        let (said, ctx) = (self.said.clone(), ctx.clone());
        self.icon = self.on.then(|| Icon::new(words(), move |s| { *said.lock().unwrap() = Some(s); ctx.request_repaint() }));
    }

    /// Without an icon that shows, nobody could get the window back.
    fn can_hide(&self) -> bool { self.on && !self.leaving && (cfg!(test) || self.icon.as_ref().is_some_and(Icon::shows)) }

    fn hide(&mut self, ctx: &egui::Context, yes: bool) {
        self.hidden = yes;
        if let Some(i) = &self.icon { i.rests(yes) }
        ctx.send_viewport_cmd(ViewportCommand::Visible(!yes));
        if !yes { for c in [ViewportCommand::Minimized(false), ViewportCommand::Focus] { ctx.send_viewport_cmd(c) } }
    }
}

fn words() -> [&'static str; 2] { [t("Open BridgeCraft"), t("Quit")] }

/// At login: there is only the icon, and no window is made until someone wants one. False if they quit.
#[cfg(not(target_arch = "wasm32"))]
pub fn wait_there() -> bool {
    if !cfg!(windows) { return true }
    if bridgecraft_core::tray::there_is_another() { return false }
    let (send, said) = std::sync::mpsc::channel();
    let icon = Icon::new(words(), move |s| { let _ = send.send(s); });
    icon.rests(true);
    said.recv() == Ok(Said::Open)
}

impl Bridge {
    pub fn stays_in_tray(&self) -> bool { self.tray.on }

    pub fn stay_in_tray(&mut self, on: bool) {
        if let Err(e) = fsutil::remember(&self.tray.file, on) { self.message = tr!("Couldn't save that: {why}", why = e); return }
        self.tray.on = on;
        self.tray.show_icon(&self.ctx);
    }

    pub fn starts_at_login(&self) -> bool { std::env::current_exe().is_ok_and(|e| at_login::is_on(&e)) }

    pub fn start_at_login(&mut self, on: bool) {
        if !std::env::current_exe().is_ok_and(|e| at_login::turn(&e, on)) { self.message = t("Windows didn't take that. Its settings may be managed by someone else").into() }
    }

    /// Closes for good, also if closing would otherwise only hide the window.
    pub fn quit(&mut self) {
        self.tray.leaving = true;
        self.ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// Does what was chosen at the icon.
    pub fn heed_tray(&mut self, ctx: &egui::Context) {
        let said = self.tray.said.lock().unwrap().take();
        match said {
            Some(Said::Open) => self.tray.hide(ctx, false),
            Some(Said::Quit) => self.quit(),
            None => {}
        }
    }

    /// The window was asked to close. Stars that a friend's room hasn't saved are asked about
    /// first. A room is never left open where nobody sees it.
    pub fn mind_closing(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) { return }
        if self.has_unsaved_stars() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.ask_about_stars();
            self.tray.leaving = false;
        } else if self.tray.can_hide() && !self.in_room() && !self.updates.is_replaced() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.tray.hide(ctx, true);
        } else if self.moving.holds_closing() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.message = t("Files are still being moved. Try again in a moment.").into();
            self.tray.leaving = false;
            if self.tray.hidden { self.tray.hide(ctx, false) }
        }
    }
}
