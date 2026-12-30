//! The icons this computer uses for files, asked for while the app runs. They
//! belong to the system and to other apps, so they are shown and never saved.
//!
//! All unsafe code for pictures is in this file.
use image::RgbaImage;
use std::path::Path;

pub use system::Session;

impl Session {
    /// The file's icon, up to `side` pixels wide. `None` where the system can't say.
    pub fn icon(&self, path: &Path, side: u32) -> Option<RgbaImage> { if online(path) { None } else { system::icon(self, path, side) } }
    /// The system's own picture of the file's contents, if it has a reader for them.
    pub fn thumbnail(&self, path: &Path, side: u32) -> Option<RgbaImage> { if online(path) { None } else { system::thumbnail(self, path, side) } }
}
/// The system would download such a file to draw it.
fn online(path: &Path) -> bool { crate::files::is_online_only(path) }

/// How many bytes of memory another program of ours uses, as Activity Monitor counts it. 0 if it has ended.
#[cfg(target_os = "macos")]
pub(crate) fn memory_of(program: u32) -> u64 {
    let mut about = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: `about` is the kind of record that this version number asks for, and all
    // zeros is a valid one, should the call fail.
    unsafe {
        libc::proc_pid_rusage(program as i32, libc::RUSAGE_INFO_V4, about.as_mut_ptr().cast());
        about.assume_init().ri_phys_footprint
    }
}

/// The same on Linux, from the system's own notes on it.
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn memory_of(program: u32) -> u64 {
    const MOST: u64 = 64 * 1024;
    let notes = crate::files::text(Path::new(&format!("/proc/{program}/status")), MOST).unwrap_or_default();
    let kb = notes.lines().find_map(|l| l.strip_prefix("VmRSS:")).and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok());
    kb.unwrap_or(0) * 1024
}

/// The same on Windows. 0 if it has ended.
#[cfg(windows)]
pub(crate) fn memory_of(program: u32) -> u64 {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut about = PROCESS_MEMORY_COUNTERS::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    // SAFETY: the handle is closed once, after its only use. `about` is a live local of the size that is given.
    unsafe {
        let Ok(it) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, program) else { return 0 };
        let known = K32GetProcessMemoryInfo(it, &mut about, size).as_bool();
        let _ = CloseHandle(it);
        if known { about.PagefileUsage as u64 } else { 0 }
    }
}

/// Whether a shortcut or a folder mentions another computer. Windows may contact it just to
/// draw the icon, and sign in there. Our own card does for such a file.
#[cfg_attr(not(windows), allow(dead_code))]
fn names_a_server(path: &Path) -> bool {
    const LONGEST: u64 = 1024 * 1024;
    let kind = crate::entry::ext_of(path);
    let folder = crate::disk::is_dir(path);
    // These are rare, and always say where something else is.
    if !folder && matches!(kind.as_str(), "scf" | "library-ms" | "searchconnector-ms" | "search-ms") { return true }
    if !folder && !matches!(kind.as_str(), "lnk" | "url") { return false }
    // A folder can name its icon in a file of its own.
    let own = path.join("desktop.ini");
    if folder && !crate::fsutil::is_taken(&own) { return false }
    let path = if folder { &own } else { path };
    // Text can be stored with one byte for each letter, or two. Without the empty ones, both look alike.
    let Ok(b) = crate::files::read(path, LONGEST) else { return true };
    let b: Vec<u8> = b.into_iter().filter(|b| *b != 0).map(|b| b.to_ascii_lowercase()).collect();
    let has = |what: &[u8]| b.windows(what.len()).any(|w| w == what);
    // An ordinary web address is only opened, but its icon can be elsewhere.
    has(b"\\\\") || (folder && [&b"//"[..], b"/\\", b"\\/", b"file:"].iter().any(|w| has(w))) || (kind == "url" && (has(b"file:") || b.split(|c| *c == b'\n').any(|l| l.trim_ascii_start().starts_with(b"iconfile") && l.windows(2).any(|w| w == b"//"))))
}

/// Our own mark for a shortcut, bottom left: a white square with an arrow.
/// Windows hands out a shortcut's icon without one.
#[cfg(any(windows, all(test, target_os = "macos")))]
fn mark_shortcut(icon: &mut RgbaImage) {
    const SIZE: f32 = 0.3; // of the icon
    const HALF_LINE: f32 = 0.06; // of the mark, like the points below
    const ARROW: [[(f32, f32); 2]; 3] = [[(0.26, 0.74), (0.72, 0.28)], [(0.40, 0.28), (0.72, 0.28)], [(0.72, 0.28), (0.72, 0.60)]];
    const INK: [f32; 3] = [20.0, 60.0, 64.0];
    let side = icon.width().min(icon.height()) as f32 * SIZE;
    let top = icon.height() - side as u32;
    for y in 0..side as u32 {
        for x in 0..side as u32 {
            let (u, v) = ((x as f32 + 0.5) / side, (y as f32 + 0.5) / side);
            let away = ARROW.iter().map(|[a, b]| {
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let along = (((u - a.0) * dx + (v - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                (u - a.0 - along * dx).hypot(v - a.1 - along * dy)
            }).fold(f32::MAX, f32::min);
            // Soft over one pixel, so the slanted line has no steps.
            let ink = ((HALF_LINE - away) * side + 0.5).clamp(0.0, 1.0);
            let [r, g, b] = INK.map(|c| (255.0 + (c - 255.0) * ink) as u8);
            icon.put_pixel(x, top + y, image::Rgba([r, g, b, 255]));
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use objc2::{rc::autoreleasepool, AnyThread};
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};
    use std::sync::Mutex;

    /// It stays on its thread, as on Windows, so that a mistake shows here too.
    pub struct Session(std::marker::PhantomData<*const ()>);
    impl Session { pub fn start() -> Self { Session(std::marker::PhantomData) } }

    /// Apple allows NSImage on any thread, one thread at a time.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    pub fn icon(_: &Session, path: &Path, side: u32) -> Option<RgbaImage> {
        let name = path.to_str()?;
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let png = autoreleasepool(|_| {
            let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(name));
            let mut area = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(side.into(), side.into()));
            // SAFETY: `area` is a live local for the whole call, and there are no hints to have a wrong type.
            let picture = unsafe { image.CGImageForProposedRect_context_hints(&mut area, None, None) }?;
            let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &picture);
            // SAFETY: the properties are empty, so none can have a wrong type.
            let png = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
            Some(png.to_vec())
        })?;
        Some(image::load_from_memory(&png).ok()?.thumbnail(side, side).into_rgba8())
    }

    /// Not needed: `pictures` uses the Mac's image converter.
    pub fn thumbnail(_: &Session, _: &Path, _: u32) -> Option<RgbaImage> { None }
}

#[cfg(windows)]
mod system {
    use super::*;
    use std::marker::PhantomData;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, IBindCtx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_ICONONLY, SIIGBF_THUMBNAILONLY};

    /// COM, switched on for one thread. The pointer keeps it from moving to another.
    pub struct Session { on: bool, _here: PhantomData<*const ()> }
    impl Session {
        pub fn start() -> Self {
            // SAFETY: always allowed; the matching call is in `drop`, on this same thread.
            let on = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            Session { on, _here: PhantomData }
        }
    }
    impl Drop for Session {
        fn drop(&mut self) {
            // SAFETY: only undoes a start that worked. Every COM object made here is
            // released inside `fetch`, so none outlives this.
            if self.on { unsafe { CoUninitialize() } }
        }
    }

    /// Frees the bitmap however we leave.
    struct Bitmap(HBITMAP);
    impl Drop for Bitmap {
        // SAFETY: we own the handle, and nothing uses it after this.
        fn drop(&mut self) { let _ = unsafe { DeleteObject(self.0.into()) }; }
    }

    pub fn icon(s: &Session, path: &Path, side: u32) -> Option<RgbaImage> {
        if names_a_server(path) { return None }
        let mut icon = fetch(s, path, side, SIIGBF_ICONONLY)?;
        if matches!(crate::entry::ext_of(path).as_str(), "lnk" | "url") { mark_shortcut(&mut icon) }
        Some(icon)
    }
    pub fn thumbnail(s: &Session, path: &Path, side: u32) -> Option<RgbaImage> { fetch(s, path, side, SIIGBF_THUMBNAILONLY) }

    fn fetch(_: &Session, path: &Path, side: u32, flags: SIIGBF) -> Option<RgbaImage> {
        let side = i32::try_from(side).ok()?;
        // SAFETY: COM is on for this thread, which `Session` proves. The name is a
        // live, zero-ended string, and the call returns an object we own.
        let item: IShellItemImageFactory = unsafe { SHCreateItemFromParsingName(&HSTRING::from(crate::handoff::plain(path)), None::<&IBindCtx>) }.ok()?;
        // SAFETY: the object is alive. The bitmap becomes ours, and `Bitmap` frees it.
        let bitmap = Bitmap(unsafe { item.GetImage(SIZE { cx: side, cy: side }, flags) }.ok()?);
        pixels(&bitmap)
    }

    fn pixels(b: &Bitmap) -> Option<RgbaImage> {
        const LARGEST: i32 = 4096;
        let mut about = BITMAP::default();
        // SAFETY: the handle is a bitmap, and `about` is as large as we say.
        let got = unsafe { GetObjectW(b.0.into(), size_of::<BITMAP>() as i32, Some((&raw mut about).cast())) };
        let (w, h) = (about.bmWidth, about.bmHeight.abs());
        if got == 0 || !(1..=LARGEST).contains(&w) || !(1..=LARGEST).contains(&h) { return None }
        // A negative height asks for the top row first, whichever way it is stored.
        let mut want = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut data = vec![0u8; w as usize * h as usize * 4];
        // SAFETY: `data` holds exactly the `h` rows of `w` 4-byte pixels that `want`
        // describes. The screen's device context is given back right after.
        let rows = unsafe {
            let screen = GetDC(None);
            let rows = GetDIBits(screen, b.0, 0, h as u32, Some(data.as_mut_ptr().cast()), &mut want, DIB_RGB_COLORS);
            ReleaseDC(None, screen);
            rows
        };
        if rows != h { return None }
        // Bitmaps without transparency leave the fourth byte at zero.
        let solid = about.bmBitsPixel < 32 || data.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
        for p in data.as_chunks_mut::<4>().0 {
            p.swap(0, 2); // blue first, to red first
            if solid { p[3] = 255 }
            // Windows stores colour already multiplied by alpha; our pictures don't.
            else if p[3] > 0 { for i in 0..3 { p[i] = (p[i] as u32 * 255 / p[3] as u32).min(255) as u8 } }
        }
        RgbaImage::from_raw(w as u32, h as u32, data)
    }
}

/// Linux desktops each do this their own way, so we draw our own cards there.
#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::*;
    /// It stays on its thread, as on Windows, so that a mistake shows here too.
    pub struct Session(std::marker::PhantomData<*const ()>);
    impl Session { pub fn start() -> Self { Session(std::marker::PhantomData) } }
    pub fn icon(_: &Session, _: &Path, _: u32) -> Option<RgbaImage> { None }
    pub fn thumbnail(_: &Session, _: &Path, _: u32) -> Option<RgbaImage> { None }
}

#[cfg(test)]
#[cfg(any(windows, target_os = "macos"))]
mod tests {
    use super::*;
    const SIDE: u32 = 256;

    fn scratch() -> (tempfile::TempDir, std::path::PathBuf) {
        let keep = tempfile::tempdir().unwrap();
        let path = keep.path().canonicalize().unwrap();
        (keep, path)
    }

    #[test]
    fn a_text_file_has_an_icon() {
        let (_keep, d) = scratch();
        let p = d.join("note.txt");
        std::fs::write(&p, "hello").unwrap();
        // On another thread, the way the app asks.
        let i = std::thread::spawn(move || Session::start().icon(&p, SIDE)).join().unwrap().expect("an icon");
        assert!(i.width().max(i.height()) >= SIDE / 2, "large: {:?}", i.dimensions());
        let shown = i.pixels().filter(|p| p[3] > 200).count();
        assert!(shown > 1000, "only {shown} visible pixels");
        assert!(i.pixels().any(|p| p[3] == 0), "the corners are see-through");
        let first = i.pixels().find(|p| p[3] > 200).unwrap();
        assert!(i.pixels().any(|p| p[3] > 200 && p != first), "more than one flat colour");
        assert!(Session::start().icon(&d, SIDE).is_some(), "folders have one too");
    }

    #[test]
    fn a_shortcut_to_another_computer_is_noticed() {
        let (_keep, d) = scratch();
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        for (n, b, yes) in [("a.lnk", wide(r"C:\\Windows\\x.exe"), true), ("b.lnk", wide(r"C:\Windows\x.exe"), false), ("c.lnk", br"\\server\share\i.ico".to_vec(), true), ("d.lnk", wide(r"\\server\i.ico"), true),
            ("e.url", b"[InternetShortcut]\r\nURL=https://example.org/\r\n".to_vec(), false), ("f.url", b"[InternetShortcut]\r\nURL=https://example.org/\r\nIconFile=//server/i.ico".to_vec(), true),
            ("g.url", b"[InternetShortcut]\r\nURL=FILE://server/x".to_vec(), true), ("h.txt", br"\\server\x".to_vec(), false)] {
            std::fs::write(d.join(n), b).unwrap();
            assert_eq!(names_a_server(&d.join(n)), yes, "{n}");
        }
    }

    #[test]
    fn so_is_a_folder_or_a_library_with_an_icon_from_there() {
        let (_keep, d) = scratch();
        for n in ["a.scf", "a.library-ms", "a.searchconnector-ms"] {
            std::fs::write(d.join(n), "").unwrap();
            assert!(names_a_server(&d.join(n)), "{n}");
        }
        let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        for (n, b, yes) in [("plain", None, false), ("own", Some(wide("[.ShellClassInfo]\r\nIconResource=C:\\icons\\a.ico,0")), false), ("far", Some(wide(r"IconResource=\\server\a.ico,0")), true),
            ("slashes", Some(b"IconFile=//server/a.ico".to_vec()), true), ("mixed.scf", Some(br"IconFile=/\server\a.ico".to_vec()), true)] {
            std::fs::create_dir(d.join(n)).unwrap();
            if let Some(b) = b { std::fs::write(d.join(n).join("desktop.ini"), b).unwrap() }
            assert_eq!(names_a_server(&d.join(n)), yes, "{n}");
        }
    }

    #[test]
    fn the_shortcut_mark_stays_in_its_corner() {
        const GREEN: image::Rgba<u8> = image::Rgba([0, 200, 0, 255]);
        for side in [1, 16, 32, SIDE] {
            let mut i = RgbaImage::from_pixel(side, side, GREEN);
            mark_shortcut(&mut i);
            assert!(i.enumerate_pixels().all(|(x, y, p)| *p == GREEN || (x < side / 2 && y >= side / 2)));
            if side >= 16 { assert!(i.pixels().any(|p| p[0] < 90 && p[2] > 30) && i.pixels().any(|p| p[0] == 255), "arrow and square at {side}") }
        }
    }

    #[test]
    #[cfg(windows)]
    fn pictures_come_back_the_right_way_up() {
        let (_keep, d) = scratch();
        let p = d.join("flag.png");
        RgbaImage::from_fn(200, 100, |_, y| image::Rgba(if y < 50 { [220, 20, 20, 255] } else { [20, 20, 220, 255] })).save(&p).unwrap();
        let t = Session::start().thumbnail(&p, SIDE).expect("Windows reads PNG");
        let (x, h) = (t.width() / 2, t.height());
        let (top, bottom) = (t.get_pixel(x, h / 4), t.get_pixel(x, h * 3 / 4));
        assert!(top[0] > 150 && top[2] < 100 && bottom[2] > 150 && bottom[0] < 100 && top[3] == 255, "{top:?} {bottom:?}");
    }

    #[test]
    #[cfg(windows)]
    fn shortcuts_show_their_program_and_an_arrow() {
        let (_keep, d) = scratch();
        let program = Path::new(r"C:\Windows\System32\notepad.exe");
        let link = d.join("Notes.lnk");
        let script = format!("$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.Save()", link.display().to_string().trim_start_matches(r"\\?\"), program.display());
        assert!(std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).status().unwrap().success());
        let s = Session::start();
        let (a, b) = (s.icon(program, SIDE).unwrap(), s.icon(&link, SIDE).unwrap());
        assert_eq!(a.dimensions(), b.dimensions());
        // How many pixels differ in each quarter: top left, top right, bottom left, bottom right.
        let mut changed = [0; 4];
        for (x, y, p) in a.enumerate_pixels() {
            if p != b.get_pixel(x, y) { changed[(y * 2 / a.height() * 2 + x * 2 / a.width()) as usize] += 1 }
        }
        assert!(changed[2] > 100 && changed[1] == 0, "only the bottom left has an arrow: {changed:?}");
    }
}
