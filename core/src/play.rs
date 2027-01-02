//! Plays a video, without its sound. Another program takes it apart and hands over one picture after the other, so that a
//! damaged or strange video can't hold up or close the window. On Linux that is ffmpeg. On a Mac and on Windows, BridgeCraft
//! starts itself with `PLAY` and uses what the system has for videos.
use crate::entry::{ext_of, Kind};
use crate::icons::memory_of;
use crate::{files, pictures};
use image::RgbaImage;
use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

/// The first argument for that process. The video and the longest side follow.
pub const PLAY: &str = "--play-video";
/// Pictures a second, whatever the video has.
pub const PER_SECOND: u32 = 30;
/// The longest side, in pixels. More would be a lot to hand over.
pub const MOST: u32 = 1280;
const MOST_MEMORY: u64 = 2 << 30;
/// How many pictures wait to be shown. While someone pauses, no more are made.
const READY: usize = 4;

/// Whether there is something here that could play it. The file isn't looked at.
pub fn can_play(path: &Path) -> bool {
    Kind::of(path) == Kind::Video && if cfg!(target_os = "macos") { pictures::is_mp4(path) } else if cfg!(windows) { pictures::is_mp4(path) && has_system() } else { cfg!(target_os = "linux") }
}

/// Whether Windows has what plays videos. Editions for Europe and Korea come without it, as does Windows Server.
#[cfg(windows)]
fn has_system() -> bool { static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new(); *HAS.get_or_init(win::starts) }
#[cfg(not(windows))]
fn has_system() -> bool { false }

/// Ends the program when it is dropped.
pub struct Film { pictures: Option<Receiver<RgbaImage>>, program: Option<Arc<Mutex<Child>>> }
pub enum Next { Picture(RgbaImage), Wait, End }

impl Film {
    /// The next picture, if it is there. Never waits.
    pub fn take(&mut self) -> Next {
        match self.pictures.as_ref().map(Receiver::try_recv) {
            Some(Ok(p)) => Next::Picture(p),
            Some(Err(TryRecvError::Empty)) => Next::Wait,
            _ => Next::End,
        }
    }

    fn of(from: impl Read + Send + 'static, program: Option<Arc<Mutex<Child>>>) -> Film {
        let (send, pictures) = sync_channel(READY);
        let watched = program.clone();
        std::thread::spawn(move || {
            let mut from = BufReader::with_capacity(1 << 20, from);
            let id = watched.as_ref().map(|p| p.lock().unwrap().id());
            let mut n = 0u32;
            while let Ok(p) = picture(&mut from) {
                if send.send(p).is_err() { break }
                n = n.wrapping_add(1);
                if n.is_multiple_of(PER_SECOND) && id.is_some_and(|id| memory_of(id) > MOST_MEMORY) { break }
            }
            if let Some(p) = watched { let _ = p.lock().unwrap().kill(); }
        });
        Film { pictures: Some(pictures), program }
    }
}
impl Drop for Film {
    fn drop(&mut self) {
        self.pictures = None;
        if let Some(p) = &self.program { let mut p = p.lock().unwrap(); let _ = p.kill(); let _ = p.wait(); }
    }
}

/// Starts playing. `None` if it can't be started, as on Linux without ffmpeg.
pub fn play(path: &Path) -> Option<Film> {
    if !can_play(path) || files::is_online_only(path) { return None }
    let mut program = if cfg!(any(target_os = "macos", windows)) {
        let mut c = Command::new(std::env::current_exe().ok()?);
        c.arg(PLAY).arg(path).arg(MOST.to_string());
        c
    } else { ffmpeg(path, MOST) };
    let mut child = program.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let from = child.stdout.take()?;
    Some(Film::of(from, Some(Arc::new(Mutex::new(child)))))
}

/// Many Linux desktops have it. It is no part of BridgeCraft.
fn ffmpeg(path: &Path, side: u32) -> Command {
    let mut c = Command::new("ffmpeg");
    c.env_remove("LD_LIBRARY_PATH");
    // By the name alone, as for a still picture.
    c.args(["-nostdin", "-v", "quiet", "-protocol_whitelist", "file,pipe", "-f", pictures::video_format(&ext_of(path)), "-i"]).arg(path);
    c.args(["-an", "-sn", "-dn", "-vf", &format!("fps={PER_SECOND},scale=w=min({side}\\,iw):h=min({side}\\,ih):force_original_aspect_ratio=decrease"), "-f", "image2pipe", "-c:v", "ppm", "-"]);
    c
}

/// One picture in the PPM format: `P6`, its width and height, 255, and then red, green and blue.
fn picture(from: &mut impl BufRead) -> io::Result<RgbaImage> {
    let strange = || io::Error::from(io::ErrorKind::InvalidData);
    let mut words = [0u32; 4];
    for (i, w) in words.iter_mut().enumerate() {
        let mut word = vec![];
        // Each is short, and one white character follows.
        loop {
            let mut b = [0];
            from.read_exact(&mut b)?;
            if b[0].is_ascii_whitespace() { break }
            word.push(b[0]);
            if word.len() > 5 { return Err(strange()) }
        }
        if i == 0 { if word != b"P6" { return Err(strange()) } } else { *w = std::str::from_utf8(&word).ok().and_then(|w| w.parse().ok()).ok_or_else(strange)? }
    }
    let [_, w, h, 255] = words else { return Err(strange()) };
    if w == 0 || h == 0 || w > MOST || h > MOST { return Err(strange()) }
    let mut rgb = vec![0; (w * h * 3) as usize];
    from.read_exact(&mut rgb)?;
    let mut rgba = vec![255; (w * h * 4) as usize];
    for (to, c) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(rgb.as_chunks::<3>().0) { to[..3].copy_from_slice(c) }
    RgbaImage::from_raw(w, h, rgba).ok_or_else(strange)
}

/// What that process does, if this is one.
pub fn is_asked(args: &[OsString]) -> Option<bool> {
    if args.first()? != PLAY { return None }
    #[cfg(any(target_os = "macos", windows))]
    if let [_, path, side] = args { return Some(side.to_str().and_then(|s| s.parse().ok()).is_some_and(|side| system::hand_over(Path::new(path), side, &mut io::stdout().lock()).is_some())) }
    Some(false)
}

/// The same without a process of its own, for tests, which can't start themselves as the app.
#[cfg(any(target_os = "macos", windows))]
pub fn play_here(path: &Path) -> Option<Film> {
    let (from, mut to) = io::pipe().ok()?;
    let path = path.to_owned();
    std::thread::spawn(move || system::hand_over(&path, MOST, &mut to));
    Some(Film::of(from, None))
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn play_here(path: &Path) -> Option<Film> { play(path) }

#[cfg(target_os = "macos")]
use mac as system;
#[cfg(windows)]
use win as system;

/// Writes each picture as often as it takes to make `PER_SECOND` of them in a second: the one before is shown until
/// this one's time has come. `next` gives each with its time in seconds.
#[cfg(any(target_os = "macos", windows))]
fn in_time(mut next: impl FnMut() -> Option<(f64, Vec<u8>)>, to: &mut impl std::io::Write) -> Option<()> {
    let (mut last, mut written, mut first) = (None::<Vec<u8>>, 0u64, None);
    while let Some((time, now)) = next() {
        let at = time - *first.get_or_insert(time);
        while let Some(p) = last.as_ref().filter(|_| (written as f64) < (at * PER_SECOND as f64).round()) { to.write_all(p).ok()?; written += 1 }
        last = Some(now);
    }
    to.write_all(&last?).ok()?;
    to.flush().ok()
}

/// A picture in BGRA, or BGR with one byte more, as PPM, turned to the right that many times.
#[cfg(any(target_os = "macos", windows, test))]
fn turned(bgra: &[u8], w: usize, h: usize, row: usize, turns: u8) -> Vec<u8> {
    let (wide, high) = if turns % 2 == 1 { (h, w) } else { (w, h) };
    let mut out = format!("P6\n{wide} {high}\n255\n").into_bytes();
    out.reserve(w * h * 3);
    // Most videos lie as they are, and this is much faster.
    if turns == 0 {
        for line in bgra.chunks(row).take(h) { for c in line[..w * 4].as_chunks::<4>().0 { out.extend_from_slice(&[c[2], c[1], c[0]]) } }
        return out;
    }
    for y in 0..high {
        for x in 0..wide {
            let (from_x, from_y) = match turns { 1 => (y, h - 1 - x), 2 => (w - 1 - x, h - 1 - y), 3 => (w - 1 - y, x), _ => (x, y) };
            let at = from_y * row + from_x * 4;
            out.extend([bgra[at + 2], bgra[at + 1], bgra[at]]);
        }
    }
    out
}

#[cfg(target_os = "macos")]
mod mac {
    use super::turned;
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::AnyObject;
    use objc2_av_foundation::{AVAssetReader, AVAssetReaderTrackOutput, AVMediaTypeVideo, AVURLAsset};
    use objc2_core_foundation::CFString;
    use objc2_core_media::CMSampleBuffer;
    use objc2_core_video::{kCVPixelBufferHeightKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelFormatType_32BGRA, CVPixelBuffer,
        CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress};
    use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
    use std::io::Write;
    use std::path::Path;

    /// Writes the video as pictures, `PER_SECOND` of them for each second, until it ends or nobody reads them any more.
    pub fn hand_over(path: &Path, side: u32, to: &mut impl Write) -> Option<()> {
        let url = NSURL::from_file_path(path)?;
        // SAFETY: a key of the system is a CFString, which is an NSString as well. The dictionary has what these keys want: numbers.
        // The reader is asked only after it has started, and has one output, which was made for a track of its own video.
        let (reader, output, turns) = unsafe {
            let video = AVURLAsset::URLAssetWithURL_options(&url, None);
            #[allow(deprecated)] // The new way answers later, and nothing else happens here.
            let track = video.tracksWithMediaType(AVMediaTypeVideo?).firstObject()?;
            let (size, t) = (track.naturalSize(), track.preferredTransform());
            let k = (side as f64 / size.width.max(size.height)).min(1.0);
            if !k.is_finite() || k <= 0.0 { return None }
            let even = |n: f64| ((n * k / 2.0).round().max(1.0) * 2.0) as u32;
            let text = |key: &'static CFString| &*(key as *const CFString).cast::<NSString>();
            let numbers = [NSNumber::new_u32(kCVPixelFormatType_32BGRA), NSNumber::new_u32(even(size.width)), NSNumber::new_u32(even(size.height))];
            let keys = [text(kCVPixelBufferPixelFormatTypeKey), text(kCVPixelBufferWidthKey), text(kCVPixelBufferHeightKey)];
            let want: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(&keys, &numbers.each_ref().map(|n| -> &AnyObject { n }));
            let output = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(&track, Some(&want));
            output.setAlwaysCopiesSampleData(false);
            let reader = AVAssetReader::assetReaderWithAsset_error(&video).ok()?;
            if !reader.canAddOutput(&output) { return None }
            reader.addOutput(&output);
            if !reader.startReading() { return None }
            (reader, output, quarter_turns(t.a, t.b))
        };
        // SAFETY: as above.
        let done = super::in_time(|| autoreleasepool(|_| unsafe {
            // Some have no picture in them.
            loop { let s = output.copyNextSampleBuffer()?; if let Some(p) = ppm(&s, turns) { return Some((s.presentation_time_stamp().seconds(), p)) } }
        }), to);
        drop(reader);
        done
    }

    /// Phones save a video as the camera lay, and how to turn it. To the right.
    pub fn quarter_turns(a: f64, b: f64) -> u8 { match (a.round() as i32, b.round() as i32) { (0, 1) => 1, (-1, 0) => 2, (0, -1) => 3, _ => 0 } }

    /// # Safety
    /// The pictures in it are in the format BGRA.
    unsafe fn ppm(s: &CMSampleBuffer, turns: u8) -> Option<Vec<u8>> {
        // SAFETY: it says so itself.
        let p = unsafe { s.image_buffer() }?;
        let p: &CVPixelBuffer = &p;
        // SAFETY: it is unlocked below, in the same way.
        if unsafe { CVPixelBufferLockBaseAddress(p, CVPixelBufferLockFlags::ReadOnly) } != 0 { return None }
        let (w, h, row, start) = (CVPixelBufferGetWidth(p), CVPixelBufferGetHeight(p), CVPixelBufferGetBytesPerRow(p), CVPixelBufferGetBaseAddress(p).cast::<u8>());
        let out = (!start.is_null() && row >= w * 4).then(|| {
            // SAFETY: while it is locked, there are `h` rows of `row` bytes, and nobody writes to them.
            turned(unsafe { std::slice::from_raw_parts(start, row * h) }, w, h, row, turns)
        });
        // SAFETY: it was locked above.
        unsafe { CVPixelBufferUnlockBaseAddress(p, CVPixelBufferLockFlags::ReadOnly) };
        out
    }
}

/// Media Foundation, which every Windows has, though some editions for Europe and Korea only with the Media Feature Pack.
#[cfg(windows)]
mod win {
    use super::turned;
    use std::io::Write;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

    pub fn starts() -> bool {
        // SAFETY: each start is ended again.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE).is_ok() && MFShutdown().is_ok() }
    }

    /// Writes the video as pictures, `PER_SECOND` of them for each second, until it ends or nobody reads them any more.
    pub fn hand_over(path: &Path, side: u32, to: &mut impl Write) -> Option<()> {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the path ends with a zero and lives longer than the reader is made. Everything else is owned by
        // `windows`, which releases it.
        let (reader, w, h, turns) = unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            MFStartup(MF_VERSION, MFSTARTUP_LITE).ok()?;
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 1).ok()?;
            let attributes = attributes?;
            // It turns what the video has into pictures of BGR.
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).ok()?;
            let reader = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attributes).ok()?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).ok()?;
            reader.SetStreamSelection(VIDEO, true).ok()?;
            let turns = reader.GetNativeMediaType(VIDEO, 0).ok().and_then(|t| t.GetUINT32(&MF_MT_VIDEO_ROTATION).ok()).map_or(0, quarter_turns);
            let want = MFCreateMediaType().ok()?;
            want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
            want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).ok()?;
            reader.SetCurrentMediaType(VIDEO, None, &want).ok()?;
            let size = reader.GetCurrentMediaType(VIDEO).ok()?.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
            let (w, h) = ((size >> 32) as usize, (size & 0xFFFF_FFFF) as usize);
            if w == 0 || h == 0 || w > 1 << 14 || h > 1 << 14 { return None }
            (reader, w, h, turns)
        };
        // Every how many pixels one is taken, so that it fits. Quick, and good enough for a small preview.
        let step = w.max(h).div_ceil(side as usize).max(1);
        let next = || loop {
            let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
            // SAFETY: as above.
            unsafe { reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample)).ok()? };
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 | MF_SOURCE_READERF_ERROR.0 as u32) != 0 { return None }
            // Some have no picture in them. Time is in ten millionths of a second.
            if let Some(p) = sample.and_then(|s| ppm(&s, w, h, step, turns)) { return Some((time as f64 / 1e7, p)) }
        };
        super::in_time(next, to)
    }

    /// Phones save a video as the camera lay. Windows says how far that is turned to the left, so it is turned back, to the right.
    pub fn quarter_turns(degrees: u32) -> u8 { match degrees { 90 => 3, 180 => 2, 270 => 1, _ => 0 } }

    fn ppm(sample: &IMFSample, w: usize, h: usize, step: usize, turns: u8) -> Option<Vec<u8>> {
        // SAFETY: while it is locked, `pitch` bytes apart there are `h` rows of `w` pixels, and nobody writes to them.
        // `pitch` is below zero when the last row comes first.
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer().ok()?;
            let flat = buffer.cast::<IMF2DBuffer>().ok()?;
            let (mut first, mut pitch) = (std::ptr::null_mut(), 0i32);
            flat.Lock2D(&mut first, &mut pitch).ok()?;
            let rows = (!first.is_null() && pitch.unsigned_abs() as usize >= w * 4).then(|| {
                let row = |y: usize| std::slice::from_raw_parts(first.offset(y as isize * pitch as isize), w * 4);
                // Taken apart into rows that follow each other, with every `step`th pixel.
                let (sw, sh) = (w.div_ceil(step), h.div_ceil(step));
                let mut small = Vec::with_capacity(sw * sh * 4);
                for y in (0..h).step_by(step) { for c in row(y).as_chunks::<4>().0.iter().step_by(step) { small.extend_from_slice(c) } }
                turned(&small, sw, sh, sw * 4, turns)
            });
            let _ = flat.Unlock2D();
            rows
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pictures_are_read_one_after_the_other_and_strange_ones_end_it() {
        let two = b"P6\n2 1\n255\n\x01\x02\x03\x04\x05\x06P6 1 1 255 \x07\x08\x09";
        let mut from = &two[..];
        assert_eq!(picture(&mut from).unwrap().into_raw(), [1, 2, 3, 255, 4, 5, 6, 255]);
        assert_eq!(picture(&mut from).unwrap().into_raw(), [7, 8, 9, 255]);
        assert!(picture(&mut from).is_err());
        for bad in ["P5\n1 1\n255\nabc", "P6\n0 1\n255\n", "P6\n1 1\n254\nabc", "P6\n1 1\n255\nab", "P6\n9999 9999\n255\n", "P6\n-1 1\n255\nabc", "P6\n1111111", "", "hello"] { assert!(picture(&mut bad.as_bytes()).is_err(), "{bad}") }
    }

    #[test]
    fn a_video_of_a_phone_is_turned() {
        // Red, green and blue in a row, with something left over at the end of it.
        let row = [0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0, 9, 9, 9, 9];
        let (r, g, b) = ([255u8, 0, 0], [0u8, 255, 0], [0u8, 0, 255]);
        for (turns, size, want) in [(0, "3 1", [r, g, b]), (1, "1 3", [r, g, b]), (2, "3 1", [b, g, r]), (3, "1 3", [b, g, r])] {
            assert_eq!(turned(&row, 3, 1, 16, turns), [format!("P6\n{size}\n255\n").as_bytes(), &want.concat()].concat(), "{turns}");
        }
        #[cfg(target_os = "macos")]
        assert_eq!([(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)].map(|(a, b)| mac::quarter_turns(a, b)), [0, 1, 2, 3]);
        #[cfg(windows)]
        assert_eq!([0, 90, 180, 270, 45].map(win::quarter_turns), [0, 3, 2, 1, 0]);
    }

    /// Two seconds: first red, then blue. No videos are kept in the project, so ffmpeg makes it.
    #[test]
    fn a_video_plays_at_its_own_speed_and_a_damaged_one_ends_at_once() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("-a b.mp4");
        let half = |c: &str| format!("color={c}:size=160x80:rate=10:duration=1");
        let made = Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", &half("red"), "-f", "lavfi", "-i", &half("blue"), "-filter_complex", "concat", "-pix_fmt", "yuv420p", "-c:v", "mpeg4", "-q:v", "2"]).arg(&p).status();
        let Ok(made) = made else { assert!(!cfg!(target_os = "linux") || std::env::var_os("CI").is_none(), "ffmpeg is needed for this test"); return };
        assert!(made.success());
        // Only Windows can be without what plays it.
        if cfg!(windows) && !can_play(&p) { return }
        assert!(can_play(&p));
        let all = |mut f: Film| {
            let (mut out, start) = (vec![], std::time::Instant::now());
            loop {
                match f.take() { Next::Picture(p) => out.push(p), Next::End => return out, Next::Wait => std::thread::sleep(std::time::Duration::from_millis(2)) }
                assert!(start.elapsed().as_secs() < 30, "it never ends");
            }
        };
        let seen = all(play_here(&p).unwrap());
        assert!((55..=62).contains(&seen.len()), "{} pictures for two seconds", seen.len());
        for (i, red) in [(3, true), (25, true), (35, false), (54, false)] {
            let px = seen[i].get_pixel(80, 40).0;
            assert!(seen[i].dimensions() == (160, 80) && (px[0] > 150) == red && (px[2] > 150) != red, "{i}: {px:?}");
        }
        // Someone who goes on doesn't wait for the rest.
        let mut early = play_here(&p).unwrap();
        while matches!(early.take(), Next::Wait) { std::thread::sleep(std::time::Duration::from_millis(2)) }
        drop(early);
        let whole = std::fs::read(&p).unwrap();
        for bad in [&whole[..whole.len() / 3], b"hello", b""] { std::fs::write(&p, bad).unwrap(); assert!(all(play_here(&p).unwrap()).len() < 62) }
        assert!(play(&d.path().join("a.txt")).is_none());
    }
}
