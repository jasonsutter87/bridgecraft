//! Letters that our own font lacks, from the fonts of the computer. Those for Chinese alone would
//! make the app several times as large.
use bridgecraft_core::files;
use eframe::egui::{Context, FontData, FontDefinitions, FontFamily};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Room for the largest that systems come with.
const LARGEST: u64 = 160 * 1024 * 1024;

/// A letter to know them by, and where the systems keep a font that has it. The number is its place in the file.
struct Script { letter: char, fonts: &'static [(&'static str, u32)] }

/// Chinese and Japanese write some of the same letters differently, so each has its own first.
fn script(code: &str) -> Option<Script> {
    Some(match code {
        "ja" => Script { letter: 'あ', fonts: &[
            ("/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc", 0), ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
            ("YuGothR.ttc", 0), ("meiryo.ttc", 0), ("msgothic.ttc", 0), ("NotoSansCJK-Regular.ttc", 0), ("NotoSansCJKjp-Regular.otf", 0), ("NotoSansJP-Regular.otf", 0), ("ipag.ttf", 0), ("TakaoPGothic.ttf", 0), ("DroidSansFallbackFull.ttf", 0)] },
        "ko" => Script { letter: '한', fonts: &[
            ("/System/Library/Fonts/AppleSDGothicNeo.ttc", 0),
            ("malgun.ttf", 0), ("NotoSansCJK-Regular.ttc", 1), ("NotoSansCJKkr-Regular.otf", 0), ("NotoSansKR-Regular.otf", 0), ("NanumGothic.ttf", 0), ("DroidSansFallbackFull.ttf", 0)] },
        "zh" => Script { letter: '们', fonts: &[
            ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0), ("/System/Library/Fonts/STHeiti Light.ttc", 0),
            ("msyh.ttc", 0), ("simsun.ttc", 0), ("NotoSansCJK-Regular.ttc", 2), ("NotoSansCJKsc-Regular.otf", 0), ("NotoSansSC-Regular.otf", 0), ("wqy-microhei.ttc", 0), ("wqy-zenhei.ttc", 0), ("DroidSansFallbackFull.ttf", 0)] },
        "th" => Script { letter: 'ก', fonts: &[
            ("/System/Library/Fonts/Supplemental/Thonburi.ttc", 0), ("/System/Library/Fonts/ThonburiUI.ttc", 0),
            ("LeelawUI.ttf", 0), ("tahoma.ttf", 0), ("NotoSansThai-Regular.ttf", 0), ("NotoSansThai-Regular.otf", 0), ("Garuda.ttf", 0), ("Loma.ttf", 0)] },
        "lo" => Script { letter: 'ກ', fonts: &[
            ("/System/Library/Fonts/Supplemental/Lao Sangam MN.ttf", 0), ("/System/Library/Fonts/Supplemental/Lao MN.ttc", 0),
            ("LeelawUI.ttf", 0), ("NotoSansLao-Regular.ttf", 0), ("NotoSansLao-Regular.otf", 0), ("Phetsarath_OT.ttf", 0)] },
        // Our own font lacks some letters of Vietnamese, but egui's have them.
        _ => return None,
    })
}

/// Where this system keeps its fonts. Linux has them in folders by maker.
fn folders() -> Vec<PathBuf> {
    if cfg!(windows) { return vec![std::env::var_os("WINDIR").map_or_else(|| r"C:\Windows".into(), PathBuf::from).join("Fonts")] }
    if cfg!(target_os = "linux") { return vec!["/usr/share/fonts".into(), "/run/host/fonts".into(), "/usr/local/share/fonts".into()] }
    vec![]
}

/// Finds a file by its name in these folders and the ones inside. Neither deep nor for long.
fn find(folders: &[PathBuf], name: &str) -> Option<PathBuf> {
    const DEEP: usize = 4;
    const MOST: usize = 4000;
    let mut left: Vec<(PathBuf, usize)> = folders.iter().map(|f| (f.clone(), 0)).collect();
    let mut seen = 0;
    while let Some((folder, deep)) = left.pop() {
        for e in bridgecraft_core::disk::read_dir(&folder).into_iter().flatten().flatten() {
            seen += 1;
            if seen > MOST { return None }
            let p = e.path();
            if e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)) { return Some(p) }
            if deep < DEEP && bridgecraft_core::disk::is_dir(&p) { left.push((p, deep + 1)) }
        }
    }
    None
}

/// The first one that is there and really has the letter. egui can't go on with a damaged font.
fn load(s: &Script) -> Option<FontData> {
    let folders = folders();
    s.fonts.iter().find_map(|&(name, index)| {
        let at = if name.starts_with('/') { PathBuf::from(name) } else { find(&folders, name)? };
        let bytes = files::read(Path::new(&at), LARGEST).ok()?;
        has(&bytes, index, s.letter).then(|| FontData { index, ..FontData::from_owned(bytes) })
    })
}
fn has(font: &[u8], index: u32, letter: char) -> bool {
    use skrifa::MetadataProvider;
    skrifa::FontRef::from_index(font, index).is_ok_and(|f| f.charmap().map(letter).is_some())
}

/// The fonts for a language. False if the computer has none for its letters.
pub fn use_for(ctx: &Context, code: &str) -> bool {
    let mut all = FontDefinitions::default();
    all.font_data.insert("brand".into(), Arc::new(FontData::from_static(include_bytes!("../assets/FamiljenGrotesk.ttf"))));
    // The brand font first; egui's own fonts still cover what it lacks.
    all.families.entry(FontFamily::Proportional).or_default().insert(0, "brand".into());
    let wanted = script(code);
    let own = wanted.as_ref().and_then(load);
    let ok = wanted.is_none() || own.is_some();
    if let Some(f) = own {
        all.font_data.insert(code.into(), Arc::new(f));
        for f in [FontFamily::Proportional, FontFamily::Monospace] { let l = all.families.entry(f).or_default(); l.insert(1.min(l.len()), code.into()) }
    }
    ctx.set_fonts(all);
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_font_is_never_used() {
        let ours: &[u8] = include_bytes!("../assets/FamiljenGrotesk.ttf");
        assert!(has(ours, 0, 'a') && !has(ours, 0, 'あ') && !has(ours, 3, 'a') && !has(b"nonsense", 0, 'a'));
        for n in [0, 4, 100, 1000] { assert!(!has(&ours[..n], 0, 'a')) }
    }

    /// The Macs we test on have a font for each. Others may lack one, but what they have must do.
    #[test]
    fn every_language_shows_all_its_letters() {
        for l in crate::lang::ALL {
            let ctx = Context::default();
            let there = use_for(&ctx, l.code);
            assert!(there || cfg!(not(target_os = "macos")), "{}", l.code);
            if !there { println!("no font for {}", l.code); continue }
            let mut out = ctx.run_ui(Default::default(), |ui| ui.ctx().fonts_mut(|f| {
                let font = eframe::egui::FontId::proportional(14.0);
                for c in l.words().chars().filter(|c| !c.is_whitespace() && !c.is_control()) { assert!(f.has_glyph(&font, c), "{} lacks {c}", l.code) }
            }));
            out.textures_delta.clear();
        }
    }
}
