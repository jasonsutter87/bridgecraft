//! "Open in": finds installed Craft and Adobe apps and passes files to them.
use std::path::{Path, PathBuf};
use std::process::Command;

/// Names to look for. Adobe adds the year, so these match as prefixes.
pub const APPS: [&str; 8] = [
    "PhotoCraft", "LightCraft", "EffectCraft", "FilmCraft",
    "Adobe Photoshop", "Adobe Lightroom", "Adobe After Effects", "Adobe Premiere Pro",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App { pub name: String, pub path: PathBuf }

/// macOS only so far. Looks in each root and one folder down, where Adobe installs.
pub fn installed(roots: &[PathBuf]) -> Vec<App> {
    let list = |d: &Path| -> Vec<PathBuf> { std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect() };
    let is_app = |p: &Path| p.extension().is_some_and(|e| e == "app");
    let mut found = Vec::new();
    for root in roots {
        for p in list(root) {
            let candidates = if is_app(&p) { vec![p] } else if p.is_dir() { list(&p) } else { vec![] };
            for c in candidates.into_iter().filter(|c| is_app(c)) {
                let name = c.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let known = APPS.iter().any(|a| name == *a || name.strip_prefix(a).is_some_and(|r| {
                    let r = r.trim_start_matches(" Classic").trim();
                    r.is_empty() || r.chars().all(|c| c.is_ascii_digit())
                }));
                if known { found.push(App { name, path: c }) }
            }
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

pub fn default_roots() -> Vec<PathBuf> {
    let mut v = vec![PathBuf::from("/Applications")];
    if let Some(h) = std::env::var_os("HOME") { v.push(PathBuf::from(h).join("Applications")) }
    v
}

pub fn open(app: &App, files: &[PathBuf]) -> Result<(), String> { launch(Some(app), files) }

/// Opens files in whatever app the system uses for them.
pub fn open_default(files: &[PathBuf]) -> Result<(), String> { launch(None, files) }

fn launch(app: Option<&App>, files: &[PathBuf]) -> Result<(), String> {
    if !cfg!(target_os = "macos") { return Err("Open in is only built for Mac so far".into()) }
    let mut cmd = Command::new("/usr/bin/open");
    if let Some(a) = app { cmd.arg("-a").arg(&a.path); }
    let out = cmd.args(files).output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_owned()) }
}
