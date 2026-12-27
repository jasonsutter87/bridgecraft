//! How Linux desktops describe an installed app, Flatpaks included: a small `.desktop` file with
//! its name and how to start it. Only reads what it says, and starts nothing.
//!
//! Source: the Desktop Entry Specification 1.5 of freedesktop.org.
use crate::files;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    /// The program and what follows it, with codes such as `%F` where files go.
    words: Vec<String>,
    /// Whether menus show it.
    pub shown: bool,
}

/// None if this isn't an app with a window of its own.
pub fn read(path: &Path) -> Option<Entry> {
    const MOST: u64 = 256 * 1024;
    parse(&files::text(path, MOST).ok()?)
}

fn parse(text: &str) -> Option<Entry> {
    // Other groups describe further actions, with names and programs of their own.
    let ours = text.lines().map(str::trim).skip_while(|l| *l != "[Desktop Entry]").skip(1).take_while(|l| !l.starts_with('['));
    let all: Vec<(&str, &str)> = ours.filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect();
    let get = |key| all.iter().find(|l| l.0 == key).map(|l| l.1);
    let on = |key| get(key) == Some("true");
    if get("Type") != Some("Application") || on("Hidden") || on("Terminal") { return None }
    let name = unescaped(get("Name")?);
    let words = split(&unescaped(get("Exec")?))?;
    (!name.is_empty() && !words.first()?.is_empty()).then_some(Entry { name, words, shown: !on("NoDisplay") })
}

/// `\s`, `\n`, `\t`, `\r` and `\\`, which any text there can have.
fn unescaped(s: &str) -> String {
    let (mut out, mut rest) = (String::new(), s.chars());
    while let Some(c) = rest.next() {
        if c != '\\' { out.push(c); continue }
        match rest.next() { Some('s') => out.push(' '), Some('n') => out.push('\n'), Some('t') => out.push('\t'), Some('r') => out.push('\r'), Some('\\') => out.push('\\'), Some(o) => out.extend(['\\', o]), None => out.push('\\') }
    }
    out
}

/// Into words at spaces, except in double quotes. No shell ever sees it.
fn split(s: &str) -> Option<Vec<String>> {
    let (mut all, mut word, mut quoted, mut rest) = (vec![], None::<String>, false, s.chars());
    while let Some(c) = rest.next() {
        match c {
            '"' => { quoted = !quoted; word.get_or_insert_default(); }
            '\\' if quoted => word.get_or_insert_default().push(rest.next()?),
            ' ' | '\t' if !quoted => all.extend(word.take()),
            c => word.get_or_insert_default().push(c),
        }
    }
    all.extend(word);
    (!quoted).then_some(all)
}

impl Entry {
    fn has(&self, codes: &[&str]) -> bool { self.words.iter().any(|w| codes.iter().any(|c| w.contains(c))) }
    pub fn takes_files(&self) -> bool { self.has(&["%f", "%F", "%u", "%U"]) }

    /// The command for these files, or one for each if it takes a single file. A Flatpak is told
    /// in its own line that these are files, and is then allowed to read them wherever they are.
    pub fn commands(&self, desktop: &Path, files: &[PathBuf]) -> Vec<Vec<String>> {
        let one_each = !self.has(&["%F", "%U"]) && self.has(&["%f", "%u"]);
        if one_each { files.iter().map(|f| self.command(desktop, std::slice::from_ref(f))).collect() } else { vec![self.command(desktop, files)] }
    }

    fn command(&self, desktop: &Path, files: &[PathBuf]) -> Vec<String> {
        let paths = || files.iter().map(|f| f.to_string_lossy().into_owned());
        let addresses = || files.iter().map(|f| address(f));
        let mut out = vec![];
        for w in &self.words {
            match w.as_str() {
                "%F" | "%f" => out.extend(paths()),
                "%U" | "%u" => out.extend(addresses()),
                // The icon, and codes that no longer mean anything.
                "%i" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
                _ => out.push(self.filled(w, desktop, files)),
            }
        }
        if !self.takes_files() { out.extend(paths()) }
        out
    }

    /// A word with codes inside it, such as `--open=%f`.
    fn filled(&self, w: &str, desktop: &Path, files: &[PathBuf]) -> String {
        let (mut out, mut rest) = (String::new(), w.chars());
        while let Some(c) = rest.next() {
            if c != '%' { out.push(c); continue }
            match rest.next() {
                Some('%') => out.push('%'),
                Some('c') => out.push_str(&self.name),
                Some('k') => out.push_str(&desktop.to_string_lossy()),
                Some('f') => out.extend(files.first().map(|f| f.to_string_lossy().into_owned())),
                Some('u') => out.extend(files.first().map(|f| address(f))),
                _ => {}
            }
        }
        out
    }
}

/// `file:///My%20photo.jpg`
fn address(p: &Path) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"/-._~".contains(&b);
    p.to_string_lossy().bytes().fold("file://".to_owned(), |s, b| if plain(b) { s + &char::from(b).to_string() } else { s + &format!("%{b:02X}") })
}

/// Every app in these folders, which are in order of who comes first: a person's own file takes
/// the place of the system's with the same name.
pub fn all(folders: &[PathBuf]) -> Vec<(PathBuf, Entry)> {
    let mut had = std::collections::HashSet::new();
    let mut out = vec![];
    for p in folders.iter().flat_map(|d| crate::disk::read_dir(d).into_iter().flatten().flatten()).map(|e| e.path()) {
        if p.extension().is_none_or(|e| e != "desktop") || !had.insert(p.file_name().map(|n| n.to_owned())) { continue }
        if let Some(e) = read(&p) { out.push((p, e)) }
    }
    out
}

/// Where they are, by the XDG Base Directory Specification and Flatpak's own documentation.
pub fn folders() -> Vec<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
    folders_from(var("HOME").map(PathBuf::from), var("XDG_DATA_HOME").map(PathBuf::from), var("XDG_DATA_DIRS").as_deref())
}

/// The same, from the settings themselves: `XDG_DATA_HOME`, `XDG_DATA_DIRS` and the home folder.
/// A test gives its own, so it needs nothing from the environment of the other tests.
fn folders_from(home: Option<PathBuf>, data_home: Option<PathBuf>, data_dirs: Option<&std::ffi::OsStr>) -> Vec<PathBuf> {
    let own = data_home.or_else(|| home.map(|h| h.join(".local/share")));
    let shared = data_dirs.unwrap_or(std::ffi::OsStr::new("/usr/local/share:/usr/share"));
    let flatpak = [own.as_ref().map(|o| o.join("flatpak/exports/share")), Some("/var/lib/flatpak/exports/share".into()), Some("/var/lib/snapd/desktop".into())];
    let mut all: Vec<PathBuf> = own.into_iter().chain(std::env::split_paths(shared)).chain(flatpak.into_iter().flatten()).filter(|p| p.is_absolute()).map(|p| p.join("applications")).collect();
    let mut had = std::collections::HashSet::new();
    all.retain(|p| had.insert(p.clone()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(exec: &str) -> Entry { parse(&format!("# c\n[Desktop Entry]\nType=Application\nName=An App\nName[de]=Eine\nExec={exec}\n[Desktop Action new]\nName=No\nExec=no\n")).unwrap() }
    fn command(exec: &str, files: &[&str]) -> Vec<Vec<String>> { entry(exec).commands(Path::new("/a.desktop"), &files.iter().map(PathBuf::from).collect::<Vec<_>>()) }

    #[test]
    fn files_go_where_the_app_wants_them() {
        let two = ["/My photo.jpg", "/b%.png"];
        assert_eq!(command("gimp-3.0 %U", &two), [["gimp-3.0", "file:///My%20photo.jpg", "file:///b%25.png"]]);
        assert_eq!(command("app --new %F --end", &two), [["app", "--new", "/My photo.jpg", "/b%.png", "--end"]]);
        assert_eq!(command("app --open=%f", &two), [["app", "--open=/My photo.jpg"], ["app", "--open=/b%.png"]], "one at a time");
        assert_eq!(command("app %i --name %c 50%%", &two[..1]), [["app", "--name", "An App", "50%", "/My photo.jpg"]]);
        // The way Flatpak writes it. What is between the signs is opened to the app.
        assert_eq!(command("/usr/bin/flatpak run --file-forwarding org.example.App @@u %U @@", &two[..1]), [["/usr/bin/flatpak", "run", "--file-forwarding", "org.example.App", "@@u", "file:///My%20photo.jpg", "@@"]]);
    }
    #[test]
    fn no_shell_reads_it() {
        assert_eq!(command(r#""/opt/My App/run" "a \\$HOME; b" $(x) %f"#, &["/;rm"]), [["/opt/My App/run", "a $HOME; b", "$(x)", "/;rm"]]);
        for bad in ["\"open", "", "\"\" %f"] { assert_eq!(parse(&format!("[Desktop Entry]\nType=Application\nName=A\nExec={bad}\n")), None, "{bad}") }
    }
    #[test]
    fn only_apps_with_a_window_count() {
        for l in ["Type=Link", "Type=Application\nHidden=true", "Type=Application\nTerminal=true"] { assert_eq!(parse(&format!("[Desktop Entry]\n{l}\nName=A\nExec=a\n")), None, "{l}") }
        assert!(!parse("[Desktop Entry]\nType=Application\nNoDisplay=true\nName=A\nExec=a\n").unwrap().shown);
        assert!(parse("Type=Application\nName=A\nExec=a\n").is_none() && !entry("a").takes_files());
    }
    #[test]
    fn a_persons_own_comes_first() {
        let (own, shared) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for (d, n) in [(&own, "Mine"), (&shared, "Theirs")] { std::fs::write(d.path().join("a.desktop"), format!("[Desktop Entry]\nType=Application\nName={n}\nExec=a %f\n")).unwrap() }
        std::fs::write(shared.path().join("b.txt"), "x").unwrap();
        let found = all(&[own.path().into(), shared.path().into(), "/none here".into()]);
        assert_eq!(found.iter().map(|f| f.1.name.as_str()).collect::<Vec<_>>(), ["Mine"]);
    }
    // On Windows "/home/ann" isn't a whole path.
    #[cfg(unix)]
    #[test]
    fn flatpaks_are_looked_for_in_both_their_folders() {
        assert_eq!(folders_from(Some("/home/ann".into()), None, None), [
            "/home/ann/.local/share/applications",
            "/usr/local/share/applications",
            "/usr/share/applications",
            "/home/ann/.local/share/flatpak/exports/share/applications",
            "/var/lib/flatpak/exports/share/applications",
            "/var/lib/snapd/desktop/applications",
        ].map(PathBuf::from), "the person's own first, then the system's, each once");
    }
    #[cfg(unix)]
    #[test]
    fn the_xdg_settings_take_the_place_of_the_usual_folders() {
        let home = || Some("/home/ann".into());
        let dirs = |s: &'static str| Some(std::ffi::OsStr::new(s));
        let set = folders_from(home(), Some("/data/home".into()), dirs("/opt/share:/data/home/flatpak/exports/share"));
        assert_eq!(set, [
            "/data/home/applications",
            "/opt/share/applications",
            "/data/home/flatpak/exports/share/applications",
            "/var/lib/flatpak/exports/share/applications",
            "/var/lib/snapd/desktop/applications",
        ].map(PathBuf::from), "the data folder replaces ~/.local/share, and the same folder twice is one");
        // A relative folder is not where apps are installed.
        assert_eq!(folders_from(home(), None, dirs("relative/share")), [
            "/home/ann/.local/share/applications",
            "/home/ann/.local/share/flatpak/exports/share/applications",
            "/var/lib/flatpak/exports/share/applications",
            "/var/lib/snapd/desktop/applications",
        ].map(PathBuf::from));
    }
}
