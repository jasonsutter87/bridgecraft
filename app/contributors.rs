// The "Thank you" lists in Help > About, made when the app is built (build.rs): everyone who has
// written a commit, read from git, and everyone whose idea or report was used, read from
// CHANGELOG.md. Nobody has to keep them by hand, except how someone asked to be called.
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

/// Everyone that CHANGELOG.md thanks, such as "Thanks to u/Name on Reddit, and to @name on GitHub", the first one
/// first, without those who are thanked for code already.
pub fn from_changelog(text: &str, code: &[String]) -> Vec<String> {
    let mut people: Vec<String> = vec![];
    // The newest is at the top.
    for entry in text.replace("\r\n", "\n").split("\n- ").collect::<Vec<_>>().into_iter().rev() {
        let entry = entry.split("\n\n").next().unwrap_or("");
        let Some((_, thanks)) = entry.split_once("Thanks to") else { continue };
        for word in thanks.split_whitespace() {
            let word = word.trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '@' | '_' | '-'));
            let Some(login) = word.strip_prefix('@').or_else(|| word.strip_prefix("u/")) else { continue };
            // On GitHub it is the login alone, as with code. On Reddit it is what people know there.
            let name = plain(word.trim_start_matches('@'));
            let same = |p: &String| p.eq_ignore_ascii_case(&name);
            if !login.is_empty() && !people.iter().any(same) && !code.iter().any(|p| p.eq_ignore_ascii_case(login)) { people.push(name) }
        }
    }
    people
}

/// How people asked to be called, by the name that git or CHANGELOG.md has for them.
const CALLED: [(&str, &str); 1] = [("evanwitek", "Evan Witek")];

/// The names as they are shown. This comes last, since the two lists above are compared by the names from GitHub.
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
