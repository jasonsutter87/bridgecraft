//! `--gpu=integrated` and `--gpu=dedicated`, for computers with two graphics cards. OpenGL can't
//! ask for one of them, so this asks the system, for this one time. On a Mac it does nothing.
use std::ffi::OsString;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Card { Integrated, Dedicated }

const FLAG: &str = "--gpu=";

/// Takes the flag out of what the app was started with. The last one counts.
pub fn asked(args: impl Iterator<Item = OsString>) -> (Option<Card>, Vec<OsString>) {
    let mut card = None;
    let rest = args.filter(|a| {
        let Some(which) = a.to_str().and_then(|a| a.strip_prefix(FLAG)) else { return true };
        match which {
            "integrated" => card = Some(Card::Integrated),
            "dedicated" => card = Some(Card::Dedicated),
            _ => eprintln!("BridgeCraft: {FLAG}{which} isn't known. There are {FLAG}integrated and {FLAG}dedicated"),
        }
        false
    }).collect();
    (card, rest)
}

/// Call this first of all, before there are threads or a window. Keep what it gives until the window
/// is there: then the system is asked no longer, and starting without the flag is as it was.
#[cfg(target_os = "linux")]
pub fn ask_for(card: Card, rest: &[OsString]) -> Option<Asked> {
    use std::os::unix::process::CommandExt;
    let has_nvidia = std::path::Path::new("/proc/driver/nvidia/version").exists();
    // Drivers look at these when they are loaded, so the app starts over with them. If that fails, it goes on without.
    let program = std::env::current_exe().ok()?;
    let e = std::process::Command::new(program).args(rest).envs(settings(card, has_nvidia)).exec();
    eprintln!("BridgeCraft: couldn't choose the graphics card: {e}");
    None
}
/// Mesa's own, and NVIDIA's. The last one would leave a computer without NVIDIA's driver with no window at all.
#[cfg(any(target_os = "linux", test))]
fn settings(card: Card, has_nvidia: bool) -> Vec<(&'static str, &'static str)> {
    match card {
        Card::Integrated => vec![("DRI_PRIME", "0"), ("__NV_PRIME_RENDER_OFFLOAD", "0")],
        Card::Dedicated if has_nvidia => vec![("DRI_PRIME", "1"), ("__NV_PRIME_RENDER_OFFLOAD", "1"), ("__GLX_VENDOR_LIBRARY_NAME", "nvidia")],
        Card::Dedicated => vec![("DRI_PRIME", "1")],
    }
}

/// Puts back what was there before when it is dropped.
#[cfg(windows)]
pub struct Asked { key: String, exe: String, was: Option<String> }
#[cfg(not(windows))]
pub struct Asked;
impl Asked {
    /// The window is there, and one of the cards draws it.
    pub fn done(self) {}
}

#[cfg(target_os = "macos")]
pub fn ask_for(_: Card, _: &[OsString]) -> Option<Asked> { eprintln!("BridgeCraft: on a Mac the system always chooses the graphics card"); None }

/// The list behind Settings > System > Display > Graphics.
#[cfg(windows)]
pub fn ask_for(card: Card, _: &[OsString]) -> Option<Asked> {
    Asked::new(r"Software\Microsoft\DirectX\UserGpuPreferences", std::env::current_exe().ok()?.to_str()?, card)
}
#[cfg(windows)]
impl Asked {
    fn new(key: &str, exe: &str, card: Card) -> Option<Asked> {
        let was = crate::registry::text(key, exe);
        crate::registry::write(key, exe, &with(was.as_deref().unwrap_or(""), card)).then(|| Asked { key: key.into(), exe: exe.into(), was })
    }
}
#[cfg(windows)]
impl Drop for Asked {
    fn drop(&mut self) {
        let _ = match &self.was { Some(w) => crate::registry::write(&self.key, &self.exe, w), None => crate::registry::remove(&self.key, &self.exe) };
    }
}
/// Windows keeps other choices about an app in the same text, such as for HDR.
#[cfg(any(windows, test))]
fn with(was: &str, card: Card) -> String {
    const NAME: &str = "GpuPreference=";
    let others: String = was.split(';').filter(|p| !p.is_empty() && !p.starts_with(NAME)).map(|p| format!("{p};")).collect();
    format!("{others}{NAME}{};", match card { Card::Integrated => 1, Card::Dedicated => 2 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_and_the_folder_go_together() {
        let of = |all: &[&str]| { let (c, rest) = asked(all.iter().map(OsString::from)); (c, rest.into_iter().map(|a| a.into_string().unwrap()).collect::<Vec<_>>()) };
        let photos = vec!["/photos".to_owned()];
        assert_eq!(of(&["/photos"]), (None, photos.clone()));
        for all in [["--gpu=dedicated", "/photos"], ["/photos", "--gpu=dedicated"]] { assert_eq!(of(&all), (Some(Card::Dedicated), photos.clone())) }
        assert_eq!(of(&["--gpu=dedicated", "--gpu=integrated"]), (Some(Card::Integrated), vec![]));
        assert_eq!(of(&["--gpu=fast", "/photos"]), (None, photos), "a wrong one is no folder either");
        assert_eq!(of(&["--updated", "gpu=dedicated"]).1.len(), 2);
    }

    #[test]
    fn without_nvidias_driver_it_is_not_asked_for() {
        assert!(!settings(Card::Dedicated, false).iter().any(|s| s.1 == "nvidia") && settings(Card::Dedicated, true).iter().any(|s| s.1 == "nvidia"));
        assert!(settings(Card::Integrated, true).iter().all(|s| s.1 == "0"));
    }

    #[test]
    fn what_else_windows_keeps_there_stays() {
        assert_eq!(with("", Card::Dedicated), "GpuPreference=2;");
        assert_eq!(with("AutoHDREnable=1;GpuPreference=2;", Card::Integrated), "AutoHDREnable=1;GpuPreference=1;");
    }

    #[cfg(windows)]
    #[test]
    fn it_is_only_for_this_time() {
        let k = crate::registry::Scratch::new("cards");
        let now = || crate::registry::text(&k.0, "a.exe");
        let a = Asked::new(&k.0, "a.exe", Card::Dedicated).unwrap();
        assert_eq!(now().as_deref(), Some("GpuPreference=2;"));
        drop(a);
        assert_eq!(now(), None);
        crate::registry::write(&k.0, "a.exe", "GpuPreference=1;");
        drop(Asked::new(&k.0, "a.exe", Card::Dedicated).unwrap());
        assert_eq!(now().as_deref(), Some("GpuPreference=1;"), "the person's own choice");
    }
}
