//! Debug builds can photograph their own window: set BRIDGECRAFT_SHOT to a PNG path.
use crate::act::Act;
use crate::map::Strip;
use crate::app::{Bridge, Dialog, View};
use bridgecraft_core::library::Place;
use bridgecraft_core::{drives, pictures};
use eframe::egui;
use std::path::{Path, PathBuf};

/// What BRIDGECRAFT_SHOT_<name> says.
fn var(name: &str) -> Option<String> { std::env::var(format!("BRIDGECRAFT_SHOT_{name}")).ok() }
/// Whether it is there, whatever it says.
fn set(name: &str) -> bool { std::env::var_os(format!("BRIDGECRAFT_SHOT_{name}")).is_some() }

/// With this set, the window opens on made-up drives.
pub fn wants_drives() -> bool { set("DRIVES") }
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
        let settle = var("AFTER").and_then(|s| s.parse().ok()).unwrap_or(3);
        let Some((path, since)) = self.shot.clone() else { return };
        self.shot_selects();
        self.shot_opens();
        // "start:<file>" writes the room's code there, and "join:<file>" waits for it. "large" shows one photo.
        #[cfg(not(target_arch = "wasm32"))]
        self.shot_room();
        self.shot_looks(ctx);
        if since.elapsed().as_secs() >= settle {
            self.shot = None;
            take_picture(ctx, path);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }

    /// Where it is, and a photo selected there, so that there is something to show.
    fn shot_selects(&mut self) {
        if wants_drives() && !self.at_computer() { self.act(Act::Go(Place::Computer)); self.look.left_top = set("TREE") as usize }
        if set("CATALOG") && !self.at_catalog() { self.act(Act::Go(Place::Catalog)) }
        if self.files.selected.is_empty() && !self.files.shown.is_empty() {
            let first = self.files.shown.iter().position(|&i| pictures::can_show(self.files.entries[i].kind)).unwrap_or(0);
            self.files.selected.insert(self.files.entries[self.files.shown[first]].path.clone());
            self.files.cursor = first;
        }
        // "4" selects the first four files.
        if let Some(n) = var("SELECT").and_then(|n| n.parse::<usize>().ok()) { if self.files.selected.len() < n { self.act(Act::PickAll((0..n).collect(), 0)) } }
    }

    /// Review and the dialogs that were asked for.
    fn shot_opens(&mut self) {
        if set("REVIEW") { self.review = true }
        // Turns on searching by what's in photos, which downloads the model.
        if set("SIGHT_ON") && self.sight.stage() == crate::sight::Stage::Off { self.act(Act::Sight(true)) }
        // Searches by what's in photos, if that is turned on.
        if let Some(words) = var("SIGHT") { self.sight.on = true; self.sight.words = words }
        // And by a photo like the selected one, once that is there.
        if set("SIMILAR") && !self.sight.on { self.act(Act::Similar) }
        // The Folders panel with this folder and all inside it open.
        if let (Some(p), true) = (var("FOLDERS"), self.look.left_top == 0) { self.look.left_top = 1; self.unfold(Path::new(&p)) }
        // Plays the selected video until the picture is taken.
        if set("PLAY") && !self.is_playing() { self.act(Act::PlayOrPause) }
        if set("CLOSE") && self.closeup.says.is_empty() { self.closeup.asked = Some(crate::closeup::Zoom::Swap) }
        if set("DUPLICATES") && self.forms.dialog == Dialog::None {
            self.act(Act::Ask(Dialog::Duplicates));
            self.act(Act::FindDuplicates);
        }
        // "share" checks all files, "colors" compares color settings, "sight" is about searching by photos, "import" is about other apps, "import-look" also looks at the one that is found, "catalog" is the catalog, and "move" asks where to.
        if let (Some(what), Dialog::None) = (var("DIALOG"), self.forms.dialog) {
            self.act(Act::SelectAll);
            self.act(Act::Ask(match what.as_str() { "share" => Dialog::Sharing, "colors" => Dialog::Colors, "sight" => Dialog::Sight, "catalog" => Dialog::Catalog, "import" | "import-look" => Dialog::Import, _ => Dialog::MoveFiles }));
            if what == "import-look" { self.act(Act::LookAtCatalog) }
        }
        if set("ABOUT") && self.forms.dialog == Dialog::None {
            #[cfg(target_os = "macos")]
            crate::mac_menu::choose_about();
            #[cfg(not(target_os = "macos"))]
            { self.forms.dialog = Dialog::About }
        }
    }

    /// The view, how wide the window is, and what of the map.
    fn shot_looks(&mut self, ctx: &egui::Context) {
        match var("VIEW").as_deref() { Some("filmstrip") => self.look.view = View::Filmstrip, Some("details") => self.look.view = View::Details, Some("list") => self.look.view = View::List, Some("map") => self.look.view = View::Map, Some("timeline") => self.set_view(View::Timeline), _ => {} }
        // A layout width such as 1920, whatever the size of this screen.
        if let Some(w) = var("WIDTH").and_then(|w| w.parse::<f32>().ok()) {
            let now = ctx.content_rect().width() * ctx.zoom_factor();
            ctx.set_zoom_factor(now / w);
        }
        // Where to look on the map, such as "59.9,10.7,6", and which strip to open.
        if let Some(at) = var("MAP") { self.map.look_at(&at) }
        let strip = var("STRIP").and_then(|s| if s == "none" { Some(Act::MapStrip(Strip::NoPlace)) } else { self.map.largest() });
        if let Some(a) = strip { self.act(a) }
    }
}

/// Saves what the window shows to `path`, and closes it.
fn take_picture(ctx: &egui::Context, path: PathBuf) {
    let done = ctx.clone();
    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
        let bytes: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
        if let Err(e) = image::save_buffer(&path, &bytes, img.resolution()[0] as u32, img.resolution()[1] as u32, image::ColorType::Rgba8) {
            eprintln!("screenshot failed: {e}");
        }
        done.send_viewport_cmd(egui::ViewportCommand::Close);
        done.request_repaint();
    })));
}

#[cfg(not(target_arch = "wasm32"))]
impl Bridge {
    fn shot_room(&mut self) {
        let Some(how) = var("ROOM") else { return };
        if how == "ask" { self.forms.dialog = Dialog::Together; return }
        let Some((what, file)) = how.split_once(':') else { return };
        // Two windows in one place: the covered one would never be drawn.
        let at = if what == "start" { egui::pos2(0.0, 40.0) } else { egui::pos2(160.0, 140.0) };
        if !self.in_room() { for c in [egui::ViewportCommand::OuterPosition(at), egui::ViewportCommand::Focus] { self.ctx.send_viewport_cmd(c) } }
        if self.in_room() {
            let both = set("BOTH");
            let Some(r) = self.together.room.as_mut().filter(|r| r.friend.is_some() && !r.items.is_empty() && r.chat.iter().all(|c| !c.0)) else { return };
            for (i, n) in if what == "start" { [(0, 5), (1, 3), (3, 4), (5, 2)] } else { [(0, 4), (2, 5), (3, 5), (4, 1)] } { r.give(i, n) }
            r.typing = if what == "start" { "What do you think of the first one?" } else { "Love it. The fourth is my favourite" }.into();
            r.say();
            if both { r.both = Some(4) }
            r.large = set("LARGE");
        } else if what == "start" && !self.photos_to_share().is_empty() {
            self.together.name = "Ann".into();
            self.files.selected.clear();
            self.start_room();
            if let Some(r) = &self.together.room { let _ = std::fs::write(file, &r.code); }
        } else if let ("join", Ok(code)) = (what, bridgecraft_core::files::text(std::path::Path::new(file), 100)) {
            (self.together.name, self.together.code) = ("Ben".into(), code);
            self.join_room();
        }
    }
}
