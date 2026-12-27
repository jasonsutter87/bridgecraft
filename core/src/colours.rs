//! Shows a picture in the colours that were meant. The numbers in a file mean something only
//! together with its colour profile (ICC.1), and the screen is given sRGB.
use image::RgbaImage;
use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Where the numbers of a picture come from.
#[derive(Clone, Debug, PartialEq)]
pub enum Space { Srgb, /** Cameras say so without giving the profile. */ AdobeRgb, Icc(Vec<u8>) }

/// Profiles of printers have large tables, of 2 to 3 MB. One takes several times that once it is read.
const LARGEST: usize = 4 << 20;

impl Space {
    fn profile(&self) -> Option<ColorProfile> {
        match self {
            Space::Srgb => None,
            Space::AdobeRgb => Some(ColorProfile::new_adobe_rgb()),
            Space::Icc(b) => if b.len() <= LARGEST { ColorProfile::new_from_slice(b).ok() } else { None },
        }
    }
}

/// Changes the picture to sRGB. Without a profile that can be used it stays as it is.
pub fn to_srgb(img: &mut RgbaImage, from: &Space) {
    if *from == Space::Srgb { return }
    // A profile comes from anyone, and a strange one must not cost the picture.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let Some(p) = from.profile() else { return };
        match p.color_space {
            DataColorSpace::Rgb => rgb(img, &p),
            DataColorSpace::Gray => gray(img, &p),
            // The decoder has made RGB of these already, so the profile isn't about these numbers.
            _ => None,
        };
    }));
}

fn rgb(img: &mut RgbaImage, p: &ColorProfile) -> Option<()> {
    let to = p.create_transform_8bit(Layout::Rgba, &ColorProfile::new_srgb(), Layout::Rgba, TransformOptions::default()).ok()?;
    // Most profiles are sRGB under some name. Those photos stay as they are, to the last number.
    let some: Vec<u8> = (0..512u32).flat_map(|n| [n >> 6, n >> 3 & 7, n & 7].map(|c| (c * 255 / 7) as u8).into_iter().chain([255])).collect();
    let mut seen = vec![0; some.len()];
    to.transform(&some, &mut seen).ok()?;
    if some.iter().zip(&seen).all(|(a, b)| a.abs_diff(*b) <= 2) { return Some(()) }
    let row = img.width() as usize * 4;
    let mut was = vec![0; row];
    for r in img.chunks_exact_mut(row.max(1)) {
        was.copy_from_slice(r);
        to.transform(&was, r).ok()?;
    }
    Some(())
}

/// Every gray has one answer, so 256 of them are enough.
fn gray(img: &mut RgbaImage, p: &ColorProfile) -> Option<()> {
    let to = p.create_transform_8bit(Layout::Gray, &ColorProfile::new_srgb(), Layout::Rgb, TransformOptions::default()).ok()?;
    let all: Vec<u8> = (0..=255).collect();
    let mut is = vec![0; 256 * 3];
    to.transform(&all, &mut is).ok()?;
    for x in img.pixels_mut() { for c in &mut x.0[..3] { *c = is[*c as usize * 3 + 1] } }
    Some(())
}

/// Ink on paper as it looks on a screen. 255 is full ink. `None` if the profile isn't about ink.
pub fn from_ink(cmyk: &[u8], profile: &[u8]) -> Option<Vec<u8>> {
    if profile.len() > LARGEST { return None }
    catch_unwind(|| {
        let p = ColorProfile::new_from_slice(profile).ok().filter(|p| p.color_space == DataColorSpace::Cmyk)?;
        // Its four numbers go where red, green, blue and alpha otherwise are.
        let to = p.create_transform_8bit(Layout::Rgba, &ColorProfile::new_srgb(), Layout::Rgb, TransformOptions::default()).ok()?;
        let mut out = vec![0; cmyk.len() / 4 * 3];
        to.transform(cmyk, &mut out).ok()?;
        Some(out)
    }).ok()?
}

/// What Exif says about colours when there is no profile. Cameras set to Adobe RGB write "R03" (DCF 2.0).
pub fn said_in_exif(tiff: Option<Vec<u8>>) -> Space {
    let is_adobe = tiff.and_then(|b| exif::Reader::new().continue_on_error(true).read_raw(b).or_else(|e| e.distill_partial_result(|_| {})).ok())
        .and_then(|e| match &e.get_field(exif::Tag::InteroperabilityIndex, exif::In::PRIMARY)?.value { exif::Value::Ascii(t) => Some(t.first()?.starts_with(b"R03")), _ => None });
    if is_adobe == Some(true) { Space::AdobeRgb } else { Space::Srgb }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn one(c: [u8; 4], from: &Space) -> [u8; 4] { let mut i = RgbaImage::from_pixel(3, 2, Rgba(c)); to_srgb(&mut i, from); assert!(i.pixels().all(|p| *p == i[(0, 0)])); i[(0, 0)].0 }
    fn near(a: [u8; 4], b: [u8; 4]) -> bool { a.iter().zip(&b).all(|(a, b)| a.abs_diff(*b) <= 3) }

    #[test]
    fn the_same_colour_in_other_numbers_looks_the_same() {
        let icc = |p: ColorProfile| Space::Icc(p.encode().unwrap());
        // A green and a skin tone in sRGB, and what they are in Adobe RGB and Display P3 by the formulas of those.
        for (srgb, adobe, p3) in [([60, 160, 80, 255], [102, 159, 86, 255], [89, 158, 89, 255]), ([224, 172, 140, 120], [210, 170, 140, 120], [216, 174, 145, 120])] {
            assert!(near(one(adobe, &icc(ColorProfile::new_adobe_rgb())), srgb), "{:?}", one(adobe, &icc(ColorProfile::new_adobe_rgb())));
            assert!(near(one(adobe, &Space::AdobeRgb), srgb));
            assert!(near(one(p3, &icc(ColorProfile::new_display_p3())), srgb), "{:?}", one(p3, &icc(ColorProfile::new_display_p3())));
            assert_eq!((one(srgb, &Space::Srgb), one(srgb, &icc(ColorProfile::new_srgb()))), (srgb, srgb));
        }
    }

    #[test]
    fn gray_has_a_profile_of_its_own() {
        let g = |gamma| one([100, 100, 100, 255], &Space::Icc(ColorProfile::new_gray_with_gamma(gamma).encode().unwrap()));
        let (dark, light) = (g(2.8), g(1.8));
        assert!(dark[0] < 100 && light[0] > 100 && [dark, light].iter().all(|c| c[0] == c[1] && c[1] == c[2] && c[3] == 255), "{dark:?} {light:?}");
    }

    #[test]
    fn a_broken_profile_changes_nothing() {
        let c = [10, 200, 90, 255];
        let good = ColorProfile::new_adobe_rgb().encode().unwrap();
        let mut n = 0u32;
        for cut in 0..good.len() { one(c, &Space::Icc(good[..cut].to_vec())); }
        for at in 0..good.len() { let mut b = good.clone(); n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345); b[at] ^= (n >> 16) as u8 | 1; one(c, &Space::Icc(b)); }
        for b in [vec![], b"nonsense".to_vec(), vec![0xFF; 5000], vec![0; LARGEST + 1]] { assert_eq!(one(c, &Space::Icc(b)), c) }
        assert!(from_ink(&[0; 8], &good).is_none() && from_ink(&[0; 8], b"").is_none());
    }
}
