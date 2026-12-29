//! Reads who has written BridgeCraft from git, and whose ideas are in it from CHANGELOG.md, for Help > About, and gives the Windows
//! app its icon.
#![allow(clippy::disallowed_methods)] // web/clippy.toml is about what runs in a browser, not this
use std::process::Command;

mod contributors;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=contributors.rs");
    // Changes with every commit, also in a second worktree.
    if let Some(log) = git(&["rev-parse", "--path-format=absolute", "--git-path", "logs/HEAD"]).filter(|p| std::path::Path::new(p.trim()).exists()) { println!("cargo:rerun-if-changed={}", log.trim()) }
    println!("cargo:rerun-if-changed=../CHANGELOG.md");
    let code = people();
    println!("cargo:rustc-env=BRIDGECRAFT_CONTRIBUTORS={}", contributors::called(&code).join("\t"));
    let changes = std::fs::read_to_string("../CHANGELOG.md").unwrap_or_default();
    println!("cargo:rustc-env=BRIDGECRAFT_IDEAS={}", contributors::called(&contributors::from_changelog(&changes, &code)).join("\t"));
    #[cfg(windows)]
    winresource::WindowsResource::new().set_icon("assets/icon.ico").set("FileDescription", "BridgeCraft").set("ProductName", "BridgeCraft").set("LegalCopyright", "MIT licence").compile().expect("the Windows SDK adds the icon");
}

/// Empty without git's full history: a copy with only the latest commit would
/// thank the wrong people.
fn people() -> Vec<String> {
    if git(&["rev-parse", "--is-shallow-repository"]).is_none_or(|s| s.trim() != "false") { return vec![] }
    git(&["log", "--reverse", "--format=%aN%x09%aE"]).map(|log| contributors::from_log(&log)).unwrap_or_default()
}

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}
