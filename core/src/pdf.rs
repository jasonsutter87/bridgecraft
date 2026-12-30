//! Draws any page of a PDF, the same on every system. A PDF can be made to take endless time or memory, so
//! this happens in a process of its own: BridgeCraft starts itself with `DRAW`, and stops that if it goes over a limit.
use crate::limits::{within, End};
use crate::{files, pictures};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::RgbaImage;
use std::ffi::OsString;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

/// The first argument for that process. The PDF, the page from 0, the longest side and a folder for the picture follow.
pub const DRAW: &str = "--draw-pdf-page";
const LARGEST: u64 = 512 << 20;
/// The longest side of a picture, in pixels.
pub const MOST: u32 = 4096;
const LONGEST: Duration = Duration::from_secs(20);
const MOST_MEMORY: u64 = 2 << 30;

/// A page as a picture, and how many the PDF has.
pub struct Page { pub img: RgbaImage, pub of: usize }

/// Draws a page within the limits. `None` for a damaged, locked or huge PDF, and for a page that isn't there.
pub fn page(path: &Path, n: usize, side: u32) -> Option<Page> { page_by(Command::new(std::env::current_exe().ok()?).arg(DRAW), path, n, side) }

fn page_by(program: &mut Command, path: &Path, n: usize, side: u32) -> Option<Page> {
    if files::is_online_only(path) { return None }
    // A new folder with a name nobody can guess, that only we can use.
    let mut place = tempfile::Builder::new();
    place.prefix("bridgecraft-");
    #[cfg(unix)]
    place.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    let place = place.tempdir().ok()?;
    program.arg(path).arg(n.to_string()).arg(side.to_string()).arg(place.path());
    if within(program, LONGEST, MOST_MEMORY) != End::Worked { return None }
    let made = std::fs::read_dir(place.path()).ok()?.flatten().next()?.path();
    Some(Page { of: made.file_stem()?.to_str()?.parse().ok()?, img: pictures::open_plain(&made)? })
}

/// What that process does, if this is one. The picture is named after how many pages there are.
pub fn is_asked(args: &[OsString]) -> Option<bool> {
    if args.first()? != DRAW { return None }
    // Should nobody be left who would stop it.
    std::thread::spawn(|| { std::thread::sleep(LONGEST * 2); std::process::exit(1) });
    let done = || {
        let [_, path, n, side, into] = args else { return None };
        let number = |a: &OsString| a.to_str()?.parse::<u32>().ok();
        let p = draw(Path::new(path), number(n)? as usize, number(side)?)?;
        p.img.save(Path::new(into).join(format!("{}.png", p.of))).ok()
    };
    Some(done().is_some())
}

/// Without any limits.
pub fn draw(path: &Path, n: usize, side: u32) -> Option<Page> {
    let pdf = Pdf::new(files::read(path, LARGEST).ok()?).ok()?;
    let pages = pdf.pages();
    let page = pages.get(n)?;
    let (w, h) = page.render_dimensions();
    let k = side.clamp(1, MOST) as f32 / w.max(h);
    if !(k.is_finite() && k > 0.0) { return None }
    let of = pages.len();
    let drawn = hayro::render(page, &RenderCache::new(), &InterpreterSettings::default(), &RenderSettings::default(), &PixmapSettings { x_scale: k, y_scale: k, bg_color: WHITE });
    let size = (drawn.width() as u32, drawn.height() as u32);
    // White lies behind all of it, so nothing is see-through.
    let img = RgbaImage::from_raw(size.0, size.1, drawn.data_as_u8_slice().to_vec())?;
    Some(Page { img, of })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Pages of 200 by 100 points, each in one colour.
    fn pdf(colours: &[&str]) -> Vec<u8> {
        let kids: String = (0..colours.len()).map(|i| format!("{} 0 R ", 3 + 2 * i)).collect();
        let mut parts = vec!["<</Type/Catalog/Pages 2 0 R>>".to_owned(), format!("<</Type/Pages/Kids[{kids}]/Count {}>>", colours.len())];
        for (i, c) in colours.iter().enumerate() {
            let draw = format!("{c} rg 0 0 200 100 re f");
            parts.push(format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 100]/Contents {} 0 R>>", 4 + 2 * i));
            parts.push(format!("<</Length {}>>stream\n{draw}\nendstream", draw.len()));
        }
        let (mut out, mut at) = ("%PDF-1.4\n".to_owned(), vec![]);
        for (i, p) in parts.iter().enumerate() { at.push(out.len()); out += &format!("{} 0 obj\n{p}\nendobj\n", i + 1) }
        let table = out.len();
        out += &format!("xref\n0 {}\n0000000000 65535 f \n", parts.len() + 1);
        for a in at { out += &format!("{a:010} 00000 n \n") }
        (out + &format!("trailer<</Size {}/Root 1 0 R>>\nstartxref\n{table}\n%%EOF\n", parts.len() + 1)).into_bytes()
    }
    const COLOURS: [&str; 3] = ["1 0 0", "0 1 0", "0 0 1"];

    #[test]
    fn each_page_is_drawn_at_the_size_asked_for() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("a b.pdf");
        std::fs::write(&p, pdf(&COLOURS)).unwrap();
        for (n, main) in [(0, 0), (1, 1), (2, 2)] {
            let page = draw(&p, n, 400).unwrap();
            assert_eq!((page.of, page.img.dimensions()), (3, (400, 200)));
            let px = page.img.get_pixel(200, 100).0;
            assert!((0..3).all(|c| (px[c] > 200) == (c == main)) && px[3] == 255, "page {n}: {px:?}");
        }
        assert!(draw(&p, 3, 400).is_none(), "there is no fourth");
        assert_eq!(draw(&p, 0, u32::MAX).unwrap().img.width(), MOST);
        for bad in [&b"%PDF-1.4 nothing"[..], b"", b"hello", &pdf(&COLOURS)[..90]] { std::fs::write(&p, bad).unwrap(); assert!(draw(&p, 0, 64).is_none()) }
    }

    /// This test is the process that draws. The next one starts it.
    #[test]
    #[ignore = "started by another test"]
    fn draws_what_it_is_asked_for() {
        let args: Vec<OsString> = std::env::args_os().skip_while(|a| a != DRAW).collect();
        assert_eq!(is_asked(&args), Some(true));
    }
    #[test]
    fn a_page_comes_back_from_the_other_process() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("-a.pdf");
        std::fs::write(&p, pdf(&COLOURS)).unwrap();
        let ask = |p: &Path, n| page_by(Command::new(std::env::current_exe().unwrap()).args(["--ignored", "--exact", "pdf::tests::draws_what_it_is_asked_for", "--", DRAW]), p, n, 100);
        let page = ask(&p, 1).expect("it is drawn");
        assert_eq!((page.of, page.img.dimensions(), page.img.get_pixel(50, 25).0), (3, (100, 50), [0, 255, 0, 255]));
        assert!(ask(&p, 7).is_none());
        std::fs::write(&p, "nothing").unwrap();
        assert!(ask(&p, 0).is_none());
        assert_eq!(is_asked(&["/some/folder".into()]), None, "an ordinary start");
    }
}
