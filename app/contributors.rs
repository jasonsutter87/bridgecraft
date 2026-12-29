// The first "Thank you" list in Help > About, made when the app is built (build.rs): everyone who has
// written a commit, read from git. Nobody has to keep it by hand, except how someone asked to be called.
// Those whose ideas and reports were used are thanked in CHANGELOG.md.
use std::collections::HashMap;

/// The names in `git log --reverse --format=%aN%x09%aE`, in the order people
/// joined. Programs are left out, and so is a second entry for a person who
/// changed their name or address.
pub fn from_log(log: &str) -> Vec<String> {
    let mut people = vec![];
    let mut known: HashMap<String, usize> = HashMap::new();
    for (name, email) in log.lines().filter_map(|l| l.split_once('\t')) {
        let name = plain(name);
        let email = email.trim().to_lowercase();
        if name.is_empty() || is_program(&name, &email) { continue }
        // GitHub's private addresses hold the login, sometimes after a number.
        let login = email.strip_suffix("@users.noreply.github.com").map(|l| l.rsplit('+').next().unwrap_or(l).to_owned());
        let keys = [Some(format!("name {}", name.to_lowercase())), (!email.is_empty()).then(|| format!("email {email}")), login.map(|l| format!("login {l}"))];
        let person = keys.iter().flatten().find_map(|k| known.get(k).copied()).unwrap_or_else(|| { people.push(name); people.len() - 1 });
        for k in keys.into_iter().flatten() { known.insert(k, person); }
    }
    people
}

/// How people asked to be called, by the name that git has for them.
const CALLED: [(&str, &str); 1] = [("evanwitek", "Evan Witek")];

/// The names as they are shown.
pub fn called(people: &[String]) -> Vec<String> {
    people.iter().map(|p| CALLED.iter().find(|c| c.0.eq_ignore_ascii_case(p)).map_or(p.clone(), |c| c.1.into())).collect()
}

/// One line of visible text, whatever someone chose as their name.
fn plain(name: &str) -> String {
    const LONGEST: usize = 60;
    // The same as `unseen` in core/src/fsutil.rs, which can't be used while the app is still being built.
    let hidden = |c: char| c.is_control() || matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
        | '\u{feff}' | '\u{ffa0}' | '\u{fff9}'..='\u{fffb}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}');
    let name: String = name.chars().filter(|c| !hidden(*c)).take(LONGEST).collect();
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_program(name: &str, email: &str) -> bool {
    let name = name.to_lowercase();
    let account = email.split('@').next().unwrap_or("");
    [name.as_str(), account].iter().any(|n| n.ends_with("[bot]") || n.ends_with("-bot"))
        || ["dependabot", "github-actions", "renovate", "web-flow"].contains(&name.as_str()) || email == "noreply@github.com"
}
