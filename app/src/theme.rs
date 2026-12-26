//! Colours and fonts.
use eframe::egui::{self, Color32};

/// Dark colours from brand/tokens.
pub mod color {
    use eframe::egui::Color32;
    pub const BG: Color32 = Color32::from_rgb(27, 27, 29);
    pub const PANEL: Color32 = Color32::from_rgb(34, 34, 37);
    pub const SURFACE: Color32 = Color32::from_rgb(41, 41, 44);
    pub const BORDER: Color32 = Color32::from_rgb(60, 60, 65);
    pub const TEXT: Color32 = Color32::from_rgb(236, 236, 238);
    pub const MUTED: Color32 = Color32::from_rgb(171, 171, 177);
    pub const CONTROL: Color32 = Color32::from_rgb(133, 133, 141);
    pub const GOLD: Color32 = Color32::from_rgb(243, 200, 119);
    /// The other person's stars, when two review together.
    pub const FRIEND: Color32 = Color32::from_rgb(108, 205, 212);
    pub const TEAL: Color32 = Color32::from_rgb(15, 107, 114);
    /// The map. Quiet, so that photos and names stand out.
    pub const WATER: Color32 = Color32::from_rgb(21, 32, 36);
    pub const LAND: Color32 = Color32::from_rgb(52, 55, 59);
    /// The photos behind the first of a hotspot.
    pub const PILE: Color32 = Color32::from_rgb(96, 98, 104);
    pub const FRONTIER: Color32 = Color32::from_rgb(112, 118, 124);
    /// "Danger" on dark.
    pub const REJECTED: Color32 = Color32::from_rgb(255, 156, 148);
}

/// Standard colour words, so other apps that match labels by text agree.
pub const LABELS: [(&str, Color32); 5] = [
    ("Red", Color32::from_rgb(214, 72, 66)), ("Yellow", Color32::from_rgb(222, 178, 52)),
    ("Green", Color32::from_rgb(86, 168, 92)), ("Blue", Color32::from_rgb(74, 134, 214)),
    ("Purple", Color32::from_rgb(150, 100, 200)),
];

pub fn label_color(name: &str) -> Option<Color32> {
    if name.is_empty() { return None }
    Some(LABELS.iter().find(|l| l.0 == name).map_or(Color32::GRAY, |l| l.1))
}

pub fn apply(ctx: &egui::Context) {
        ctx.set_theme(egui::Theme::Dark);
        ctx.all_styles_mut(|s| {
            let v = &mut s.visuals;
            v.selection.bg_fill = color::TEAL;
            v.selection.stroke.color = Color32::WHITE;
            v.panel_fill = color::BG;
            v.window_fill = color::SURFACE;
            v.weak_text_color = Some(color::MUTED);
            v.widgets.noninteractive.fg_stroke.color = color::TEXT;
            v.widgets.noninteractive.bg_stroke.color = color::BORDER;
            v.widgets.inactive.fg_stroke.color = color::TEXT;
        });
        // The brand font first; egui's own fonts still cover what it lacks.
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert("brand".into(), std::sync::Arc::new(egui::FontData::from_static(include_bytes!("../assets/FamiljenGrotesk.ttf"))));
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "brand".into());
        ctx.set_fonts(fonts);
}
