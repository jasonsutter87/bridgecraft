//! Staying in the tray of Windows. Here without its icon, so on every system.
use super::*;
use bridgecraft_core::tray::Said;
use eframe::egui::ViewportCommand as Order;

struct Desk { d: Scratch, home: Scratch, s: Screen, b: Bridge }
fn desk() -> Desk {
    let (d, home) = (scratch(), scratch());
    let s = Screen::new(vec2(1360.0, 860.0));
    let b = open(&s.ctx, &d, &home);
    Desk { d, home, s, b }
}
/// What the window is told when it is asked to close, or when something was chosen at the icon.
fn orders(k: &mut Desk, close: bool) -> Vec<Order> {
    let mut input = egui::RawInput::default();
    if close { input.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close) }
    let mut out = k.s.ctx.clone().run_ui(input, |ui| { let c = ui.ctx().clone(); k.b.heed_tray(&c); k.b.mind_closing(&c) });
    out.textures_delta.clear();
    out.viewport_output.into_values().flat_map(|v| v.commands).collect()
}

#[test]
fn closing_closes_until_someone_turns_it_on() {
    let mut k = desk();
    assert!(!k.b.stays_in_tray() && !orders(&mut k, true).contains(&Order::CancelClose));
    k.b.act(Act::StayInTray(true));
    let o = orders(&mut k, true);
    assert!(o.contains(&Order::CancelClose) && o.contains(&Order::Visible(false)) && k.b.tray.hidden);
    assert!(open(&k.s.ctx, &k.d, &k.home).stays_in_tray(), "it is remembered");
    k.b.act(Act::StayInTray(false));
    assert!(!orders(&mut k, true).contains(&Order::CancelClose) && !open(&k.s.ctx, &k.d, &k.home).stays_in_tray());
}

#[test]
fn the_icon_opens_the_window_and_quits() {
    let mut k = desk();
    k.b.act(Act::StayInTray(true));
    orders(&mut k, true);
    *k.b.tray.said.lock().unwrap() = Some(Said::Open);
    let o = orders(&mut k, false);
    assert!(o.contains(&Order::Visible(true)) && o.contains(&Order::Focus) && !k.b.tray.hidden);
    orders(&mut k, true);
    *k.b.tray.said.lock().unwrap() = Some(Said::Quit);
    assert!(orders(&mut k, false).contains(&Order::Close));
    assert!(!orders(&mut k, true).contains(&Order::CancelClose), "this time for good");
}

#[test]
fn quit_in_the_menu_is_for_good() {
    let mut k = desk();
    k.b.act(Act::StayInTray(true));
    k.b.act(Act::Quit);
    assert!(!orders(&mut k, true).contains(&Order::CancelClose));
}

#[test]
fn both_choices_are_in_the_window_menu_and_off() {
    let mut k = desk();
    k.s.click_text(&mut k.b, "Window");
    let t = k.s.rest(&mut k.b);
    for name in ["Stay in the tray when closed", "Start with Windows, in the tray"] { assert!(t.iter().any(|t| t.text == name), "{name}") }
    k.s.click_text(&mut k.b, "Stay in the tray when closed");
    assert!(k.b.stays_in_tray() && !k.b.starts_at_login());
}

#[test]
fn closing_waits_for_files_that_are_moving_unless_someone_insists() {
    let mut k = desk();
    k.b.patience.files = Duration::ZERO;
    let to = k.home.join("elsewhere");
    k.b.copy_until_stopped(to.clone());
    assert!(orders(&mut k, true).contains(&Order::CancelClose) && k.b.message.starts_with("Files are still being moved"));
    assert!(!orders(&mut k, true).contains(&Order::CancelClose), "the second time it closes");
    k.b.leave_moving();
    assert!(!k.b.moving.is_busy(), "and it ended first");

    // Hidden, it goes on. Quit brings the window back to say why it doesn't.
    k.b.act(Act::StayInTray(true));
    k.b.copy_until_stopped(to);
    assert!(orders(&mut k, true).contains(&Order::Visible(false)) && k.b.moving.is_busy());
    k.b.act(Act::Quit);
    let o = orders(&mut k, true);
    assert!(o.contains(&Order::CancelClose) && o.contains(&Order::Visible(true)) && !k.b.tray.hidden);
    k.b.leave_moving();
}
