//! "Open in": finds installed Craft and Adobe apps and passes files to them.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Names to look for. Adobe adds the year, so these match as prefixes.
pub const APPS: [&str; 8] = [
    "PhotoCraft", "LightCraft", "EffectCraft", "FilmCraft",
    "Adobe Photoshop", "Adobe Lightroom", "Adobe After Effects", "Adobe Premiere Pro",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App { pub name: String, pub path: PathBuf }

fn list(d: &Path) -> Vec<PathBuf> { std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect() }

/// True for a known app name, with or without a year or "Classic"/"CC" after it.
fn known(name: &str) -> bool {
    APPS.iter().any(|a| name.strip_prefix(a).is_some_and(|rest| {
        rest.split_whitespace().all(|w| w == "Classic" || w == "CC" || w.chars().all(|c| c.is_ascii_digit()))
            && (rest.is_empty() || rest.starts_with(' '))
    }))
}

fn sorted(mut v: Vec<App>) -> Vec<App> {
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v.dedup_by(|a, b| a.name == b.name);
    v
}

/// Mac: looks in each root and one folder down, where Adobe installs.
pub fn find_mac(roots: &[PathBuf]) -> Vec<App> {
    let is_app = |p: &Path| p.extension().is_some_and(|e| e == "app");
    let mut found = Vec::new();
    for p in roots.iter().flat_map(|r| list(r)) {
        for c in if is_app(&p) { vec![p] } else { list(&p) } {
            let name = c.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            if is_app(&c) && known(&name) { found.push(App { name, path: c }) }
        }
    }
    sorted(found)
}

/// Windows: a program folder with a known name, and the program inside it.
/// Adobe's program names don't always match the folder, so those are listed.
pub fn find_windows(roots: &[PathBuf]) -> Vec<App> {
    const PROGRAMS: [&str; 5] = ["Photoshop.exe", "Lightroom.exe", "Support Files/AfterFX.exe", "Adobe Premiere Pro.exe", "lightroom.exe"];
    let mut found = Vec::new();
    for dir in roots.iter().flat_map(|r| list(r)) {
        let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !dir.is_dir() || !known(&name) { continue }
        let own = format!("{name}.exe");
        let program = PROGRAMS.iter().copied().chain([own.as_str()]).map(|p| dir.join(p)).find(|p| p.is_file());
        if let Some(path) = program { found.push(App { name, path }) }
    }
    sorted(found)
}

/// The Craft and Adobe apps on this computer. Linux isn't covered yet.
pub fn installed() -> Vec<App> {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        let home = var("HOME").map(|h| h.join("Applications"));
        return find_mac(&[Some("/Applications".into()), home].into_iter().flatten().collect::<Vec<_>>());
    }
    if cfg!(windows) {
        let files = var("ProgramFiles");
        let own = var("LOCALAPPDATA").map(|d| d.join("Programs"));
        return find_windows(&[files.clone().map(|f| f.join("Adobe")), files, own].into_iter().flatten().collect::<Vec<_>>());
    }
    vec![]
}

pub fn open(app: &App, files: &[PathBuf]) -> Result<(), String> {
    if cfg!(target_os = "macos") { return run(Command::new("/usr/bin/open").arg("-a").arg(&app.path).args(files)) }
    start(Command::new(&app.path).args(files))
}

/// Opens files in whatever app the system uses for them.
pub fn open_default(files: &[PathBuf]) -> Result<(), String> {
    if cfg!(target_os = "macos") { return run(Command::new("/usr/bin/open").args(files)) }
    let opener = if cfg!(windows) { "explorer.exe" } else { "xdg-open" };
    files.iter().try_for_each(|f| start(Command::new(opener).arg(f)))
}

/// Waits for a short-lived helper and reports what it says went wrong.
fn run(cmd: &mut Command) -> Result<(), String> {
    let out = cmd.output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()) }
}

/// Starts a program and leaves it running. It gets no input or output of ours:
/// for the assistant's server, those carry the conversation.
fn start(cmd: &mut Command) -> Result<(), String> { cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(drop).map_err(|e| e.to_string()) }
