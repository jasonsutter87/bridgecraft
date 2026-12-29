//! Help > About: what this is, where to find it, and a thank-you to the people
//! who wrote it, to those whose ideas are in it, and to the sponsors. The first two lists are made when the app is built (build.rs).
use crate::act::Act;
use crate::app::Dialog;
use crate::lang::t;
use crate::tr;
use crate::theme::color;
use eframe::egui::{self, vec2, RichText, ScrollArea, TextureHandle, Ui};

pub fn links() -> [(&'static str, &'static str); 5] {
    [
        (t("Website: trybridgecraft.com"), "https://trybridgecraft.com/"),
        (t("Source code on GitHub"), "https://github.com/jasonsutter87/bridgecraft"),
        (t("MIT license"), "https://github.com/jasonsutter87/bridgecraft/blob/main/LICENSE"),
        (t("Changelog"), "https://github.com/jasonsutter87/bridgecraft/blob/main/CHANGELOG.md"),
        (t("Report a problem"), "https://github.com/jasonsutter87/bridgecraft/issues"),
    ]
}

/// Separated by tabs, which no name can hold.
pub fn contributors() -> impl Iterator<Item = &'static str> { env!("BRIDGECRAFT_CONTRIBUTORS").split('\t').filter(|n| !n.is_empty()) }
/// Whose ideas and reports were used, and who aren't among those above.
pub fn ideas() -> impl Iterator<Item = &'static str> { env!("BRIDGECRAFT_IDEAS").split('\t').filter(|n| !n.is_empty()) }

/// Who chipped in for the signing on GitHub Sponsors, which all our apps share: the same list is in SketchCraft, RenderCraft and
/// SCORMCraft. Only people whose sponsorship is public there, or who said yes. The others are counted, and never named.
pub const SPONSORS: [&str; 5] = ["Alvaro Celis", "Clark Wray", "Endi Rabbit", "yangtzu520", "Evan Witek"];
pub const PRIVATE_SPONSORS: usize = 3;

pub fn about_box(ui: &mut Ui, acts: &mut Vec<Act>, graphics: Option<&str>) {
    // For the window's title, its edges and the button.
    const AROUND: f32 = 110.0;
    let tallest = ui.ctx().content_rect().height() - AROUND;
    // As tall as what is in it, up to that. Without the second number it stops at the height a new window starts with.
    ScrollArea::vertical().max_height(tallest).min_scrolled_height(tallest).show(ui, |ui| {
        ui.vertical_centered(|ui| {
            heading(ui);
            if let Some(card) = graphics { ui.weak(tr!("Drawn by {card}", card)); }
            ui.add_space(12.0);
            for (name, to) in links() { ui.hyperlink_to(name, to); }
            thanks(ui, contributors(), ideas(), SPONSORS.into_iter(), PRIVATE_SPONSORS);
        });
        ui.add_space(12.0);
        font_licence(ui);
    });
    ui.add_space(8.0);
    ui.vertical_centered(|ui| if ui.button(t("Close")).clicked() { acts.push(Act::Ask(Dialog::None)) });
}

fn heading(ui: &mut Ui) {
    let logo = logo(ui.ctx());
    ui.add(egui::Image::new((logo.id(), vec2(96.0, 96.0))));
    ui.label(RichText::new("BridgeCraft").size(26.0).strong());
    ui.weak(tr!("Version {version}", version = env!("CARGO_PKG_VERSION")));
    ui.add_space(8.0);
    ui.label(RichText::new(t("Good file. Fetch.")).size(17.0).color(color::GOLD));
    ui.label(t("A free, open source file browser for creative work."));
}

/// The app's own icon, loaded once.
fn logo(ctx: &egui::Context) -> TextureHandle {
    let id = egui::Id::unique("about logo");
    if let Some(t) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) { return t }
    let icon = crate::app_icon();
    let img = egui::ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba);
    let t = ctx.load_texture("about logo", img, Default::default());
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// Leaves out a list that is empty, as the first one is when the app was built without git's history.
pub fn thanks<'a>(ui: &mut Ui, code: impl Iterator<Item = &'a str>, ideas: impl Iterator<Item = &'a str>, sponsors: impl Iterator<Item = &'a str>, private: usize) {
    const TALLEST: f32 = 210.0;
    let lists = [
        (t("To everyone who has written code for BridgeCraft:"), code.collect::<Vec<_>>()),
        (t("To everyone whose ideas and reports made it better:"), ideas.collect()),
        (t("To our sponsors:"), sponsors.collect()),
    ];
    if lists.iter().all(|l| l.1.is_empty()) { return }
    ui.add_space(14.0);
    ui.label(RichText::new(t("Thank you")).size(17.0).strong());
    ScrollArea::vertical().max_height(TALLEST).min_scrolled_height(TALLEST).show(ui, |ui| ui.vertical_centered(|ui| {
        for (what, names) in lists.into_iter().filter(|l| !l.1.is_empty()) {
            ui.add_space(8.0);
            ui.weak(what);
            ui.label(names.join(", "));
        }
        if private > 0 { ui.label(tr!("Private sponsors: {n}", n = private)); }
    }));
}

fn font_licence(ui: &mut Ui) {
    egui::CollapsingHeader::new(t("Familjen Grotesk font · SIL Open Font License 1.1")).id_salt("font licence").show(ui, |ui| {
        ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
            ui.weak(include_str!("../assets/OFL.txt"));
            // Only the browser version brings more fonts.
            #[cfg(target_arch = "wasm32")]
            ui.weak(include_str!("../assets/web/OFL.txt"));
        });
    });
}
