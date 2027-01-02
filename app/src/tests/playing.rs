//! Playing a video.
use super::*;

/// Two seconds: first red, then blue. No videos are kept in the project, so ffmpeg makes it. `None` where that isn't installed.
fn clip(at: &Path) -> Option<()> {
    let half = |c: &str| format!("color={c}:size=160x80:rate=10:duration=1");
    let made = std::process::Command::new("ffmpeg").args(["-v", "error", "-f", "lavfi", "-i", &half("red"), "-f", "lavfi", "-i", &half("blue"), "-filter_complex", "concat", "-pix_fmt", "yuv420p", "-c:v", "mpeg4"]).arg(at).status();
    let Ok(made) = made else { assert!(!cfg!(target_os = "linux") || std::env::var_os("CI").is_none(), "ffmpeg is needed for this test"); return None };
    assert!(made.success());
    // Some Windows can't play it.
    bridgecraft_core::play::can_play(at).then_some(())
}
fn shows(s: &Screen, b: &mut Bridge, what: &str) -> bool { s.rest(b).iter().any(|t| t.text == what) }
fn wait(s: &Screen, b: &mut Bridge, what: &str) {
    let start = Instant::now();
    while !shows(s, b, what) { assert!(start.elapsed() < WAIT, "never came: {what}"); std::thread::sleep(Duration::from_millis(5)) }
}

#[test]
fn a_video_plays_when_asked_pauses_and_stops_when_nobody_sees_it() {
    let (d, home) = (scratch(), scratch());
    if clip(&d.join("a.mp4")).is_none() { return }
    fs::write(d.join("b.mp4"), "nothing").unwrap();
    fs::write(d.join("c.txt"), "words").unwrap();
    let s = Screen::new(vec2(1360.0, 860.0));
    let mut b = open(&s.ctx, &d, &home);
    settle_files(&mut b);
    b.act(Act::Pick(0));
    for _ in 0..5 { assert!(!shows(&s, &mut b, "0:00") && !b.is_playing(), "never by itself") }
    b.act(Act::PlayOrPause);
    wait(&s, &mut b, "0:00");
    assert!(b.is_playing());
    wait(&s, &mut b, "0:01");
    b.act(Act::PlayOrPause);
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1300) { assert!(shows(&s, &mut b, "0:01"), "it is paused"); std::thread::sleep(Duration::from_millis(20)) }
    // Full-size review goes on where the preview was.
    b.act(Act::Review(true));
    assert!(b.review && shows(&s, &mut b, "0:01"));
    b.act(Act::PlayOrPause);
    let start = Instant::now();
    while b.is_playing() { s.rest(&mut b); assert!(start.elapsed() < WAIT, "it never ends"); std::thread::sleep(Duration::from_millis(5)) }
    b.act(Act::PlayOrPause);
    wait(&s, &mut b, "0:00");
    b.act(Act::Review(false));
    b.act(Act::Pick(2));
    s.rest(&mut b);
    assert!(!b.is_playing(), "nobody sees it any more");
    b.act(Act::PlayOrPause);
    assert!(!b.is_playing(), "that is no video");
    b.act(Act::Pick(1));
    b.act(Act::PlayOrPause);
    wait(&s, &mut b, "This video can't be played here");
}
