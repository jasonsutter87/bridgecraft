//! Debug builds can photograph their own window: set BRIDGECRAFT_SHOT to a PNG path.
use crate::act::Act;
use crate::map::Strip;
use crate::app::{Bridge, View};
use bridgecraft_core::library::Place;
use bridgecraft_core::{drives, pictures};
use eframe::egui;
use std::path::{Path, PathBuf};

/// With this set, the window opens on made-up drives.
pub fn wants_drives() -> bool { std::env::var_os("BRIDGECRAFT_SHOT_DRIVES").is_some() }
pub struct MadeDrives;
impl drives::Source for MadeDrives {
    fn roots(&self) -> Vec<PathBuf> { "CDEFGZ".chars().map(|l| format!("{l}:\\").into()).collect() }
    fn about(&self, root: &Path) -> Option<drives::About> {
        let (name, kind) = match root.to_str()?.chars().next()? {
            'C' => ("System", "Drive"), 'D' => ("Work Drive", "Drive"), 'F' => ("Card", "Removable drive"), 'Z' => ("Shared", "Network drive"),
            'G' => { std::thread::sleep(std::time::Duration::from_secs(3600)); return None }
            _ => return None,
        };
        Some(drives::About { name: name.into(), kind })
    }
}

impl Bridge {
    pub fn self_shot(&mut self, ctx: &egui::Context) {
        let settle = std::env::var("BRIDGECRAFT_SHOT_AFTER").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
        let Some((path, since)) = self.shot.clone() else { return };
        if wants_drives() && !self.at_computer() { self.act(Act::Go(Place::Computer)); self.look.left_top = std::env::var_os("BRIDGECRAFT_SHOT_TREE").is_some() as usize }
        if self.files.selected.is_empty() && !self.files.shown.is_empty() {
            let first = self.files.shown.iter().position(|&i| pictures::can_show(self.files.entries[i].kind)).unwrap_or(0);
            self.files.selected.insert(self.files.entries[self.files.shown[first]].path.clone());
            self.files.cursor = first;
        }
        if std::env::var_os("BRIDGECRAFT_SHOT_REVIEW").is_some() { self.review = true }
        if std::env::var_os("BRIDGECRAFT_SHOT_CLOSE").is_some() && self.closeup.says.is_empty() { self.closeup.asked = Some(crate::closeup::Zoom::Swap) }
        if std::env::var_os("BRIDGECRAFT_SHOT_DUPLICATES").is_some() && self.forms.dialog == crate::app::Dialog::None {
            self.act(Act::Ask(crate::app::Dialog::Duplicates));
            self.act(Act::FindDuplicates);
        }
        if std::env::var_os("BRIDGECRAFT_SHOT_ABOUT").is_some() && self.forms.dialog == crate::app::Dialog::None {
            #[cfg(target_os = "macos")]
            crate::mac_menu::choose_about();
            #[cfg(not(target_os = "macos"))]
            { self.forms.dialog = crate::app::Dialog::About }
        }
        match std::env::var("BRIDGECRAFT_SHOT_VIEW").as_deref() { Ok("details") => self.look.view = View::Details, Ok("list") => self.look.view = View::List, Ok("map") => self.look.view = View::Map, Ok("timeline") => self.set_view(View::Timeline), _ => {} }
        // A layout width such as 1920, whatever the size of this screen.
        if let Some(w) = std::env::var("BRIDGECRAFT_SHOT_WIDTH").ok().and_then(|w| w.parse::<f32>().ok()) {
            let now = ctx.content_rect().width() * ctx.zoom_factor();
            ctx.set_zoom_factor(now / w);
        }
        // Where to look on the map, such as "59.9,10.7,6", and which strip to open.
        if let Ok(at) = std::env::var("BRIDGECRAFT_SHOT_MAP") { self.map.look_at(&at) }
        let strip = std::env::var("BRIDGECRAFT_SHOT_STRIP").ok().and_then(|s| if s == "none" { Some(Act::MapStrip(Strip::NoPlace)) } else { self.map.largest() });
        if let Some(a) = strip { self.act(a) }
        if since.elapsed().as_secs() >= settle {
            let done = ctx.clone();
            self.shot = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let bytes: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                if let Err(e) = image::save_buffer(&path, &bytes, img.resolution()[0] as u32, img.resolution()[1] as u32, image::ColorType::Rgba8) {
                    eprintln!("screenshot failed: {e}");
                }
                done.send_viewport_cmd(egui::ViewportCommand::Close);
                done.request_repaint();
            })));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
}
