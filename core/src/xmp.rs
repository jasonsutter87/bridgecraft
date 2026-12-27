//! Reading and editing XMP packets (ISO 16684-1).
//!
//! Edits are spliced into the original text, so properties written by other
//! apps, develop settings included, survive byte for byte. A packet we cannot
//! parse is an error: it is never replaced with a fresh one.
use crate::words::t;
use crate::tr;
use crate::geo::{self, Spot};
use roxmltree::{Document, Node};
use std::ops::Range;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XMP: &str = "http://ns.adobe.com/xap/1.0/";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const EXIF: &str = "http://ns.adobe.com/exif/1.0/";
const TIFF: &str = "http://ns.adobe.com/tiff/1.0/";

pub const EMPTY: &str = "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\"></rdf:Description></rdf:RDF></x:xmpmeta>\n<?xpacket end=\"w\"?>";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tags {
    /// -1 is rejected, 0 is unrated, 1 to 5 are stars.
    pub rating: i8,
    pub label: String,
    pub keywords: Vec<String>,
}

/// Only the fields that are `Some` are changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub rating: Option<i8>,
    pub label: Option<String>,
    pub keywords: Option<Vec<String>>,
}

impl Change {
    /// Fills the fields this one leaves open.
    pub fn or(self, other: Change) -> Change {
        Change { rating: self.rating.or(other.rating), label: self.label.or(other.label), keywords: self.keywords.or(other.keywords) }
    }
}

impl From<Change> for Tags {
    fn from(c: Change) -> Tags {
        Tags { rating: c.rating.unwrap_or(0), label: c.label.unwrap_or_default(), keywords: c.keywords.unwrap_or_default() }
    }
}

/// The largest packet we read. The limits here are far above what real files
/// have: a Lightroom sidecar holds some 400 settings as attributes of one element,
/// about 20 namespaces and 15 levels, and a Photoshop file with ten thousand
/// edits in its history has some 60,000 names in 3 MB. Yet a packet at every
/// limit is still read in a few seconds.
pub const MOST_BYTES: usize = 16 * 1024 * 1024;
const MOST_LEVELS: usize = 100;
/// Elements and attributes together.
const MOST_NAMES: usize = 500_000;
/// On one element. Each is compared with all others.
const MOST_ATTRIBUTES: usize = 1_000;
/// Every element that declares one copies all those around it.
const MOST_NAMESPACES: usize = 1_000;
/// In bytes. Comparing names compares these too.
const LONGEST_NAMESPACE: usize = 256;

fn parse(text: &str) -> Result<Document<'_>, String> {
    check_size(text)?;
    Document::parse(text).map_err(|e| format!("unreadable XMP: {e}"))
}

/// One quick pass that counts what makes a packet slow to read. It needn't notice
/// damage: up to where a packet is damaged, it counts what the reader will see.
fn check_size(text: &str) -> Result<Size, String> { size_within(text, MOST_BYTES, MOST_NAMES) }

/// The same with other limits, for a file that is a long list. What takes the most time isn't its
/// length but many attributes in one place, and those limits stay.
pub(crate) fn size_within(text: &str, most_bytes: usize, most_names: usize) -> Result<Size, String> {
    let too_much = || Err(t("its XMP is too large or too complicated to read safely").into());
    if text.len() > most_bytes { return too_much() }
    let (mut rest, mut levels, mut all) = (text, 0usize, Size::default());
    while let Some(at) = rest.find('<') {
        rest = &rest[at..];
        // Nothing in these counts, whatever it looks like.
        let aside = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")].into_iter().find(|(start, _)| rest.starts_with(start));
        if let Some((start, end)) = aside {
            let Some(at) = rest[start.len()..].find(end) else { return Ok(all) };
            rest = &rest[start.len() + at + end.len()..];
            continue;
        }
        let (tag, after) = split_tag(rest);
        rest = after;
        if tag.text.starts_with("</") { levels = levels.saturating_sub(1); continue }
        all.names += 1 + tag.attributes;
        all.namespaces += tag.namespaces;
        if !tag.text.ends_with("/>") { levels += 1 }
        all.levels = all.levels.max(levels);
        if levels > MOST_LEVELS { return too_much() }
        if tag.attributes > MOST_ATTRIBUTES || all.names > most_names { return too_much() }
        if tag.longest_namespace > LONGEST_NAMESPACE { return too_much() }
        if all.namespaces > MOST_NAMESPACES { return too_much() }
    }
    Ok(all)
}

#[derive(Debug, Default)]
pub(crate) struct Size { levels: usize, names: usize, namespaces: usize }
struct Tag<'a> { text: &'a str, attributes: usize, namespaces: usize, longest_namespace: usize }

/// One tag, up to the first `>` that isn't in quotes, and what follows it. Stops
/// early when there are too many attributes.
fn split_tag(text: &str) -> (Tag<'_>, &str) {
    let (mut quote, mut word, mut attributes, mut namespaces) = (None, None, 0, 0);
    let (mut declares, mut longest_namespace) = (false, 0);
    let mut end = text.len();
    for (i, b) in text.bytes().enumerate() {
        match (quote, b) {
            (Some((q, from)), _) => if b == q {
                if declares { longest_namespace = longest_namespace.max(i - from) }
                (quote, word) = (None, None);
            },
            (None, b'"' | b'\'') => quote = Some((b, i + 1)),
            (None, b'=') => {
                attributes += 1;
                declares = word.is_some_and(|w: (usize, bool)| text.as_bytes()[w.0..].starts_with(b"xmlns"));
                namespaces += declares as usize;
                if attributes > MOST_ATTRIBUTES { break }
            }
            (None, b'>') => { end = i + 1; break }
            // Where the last word began, and whether it is still going on.
            (None, _) if b.is_ascii_whitespace() => word = word.map(|w| (w.0, false)),
            (None, _) => if !word.is_some_and(|w| w.1) { word = Some((i, true)) },
        }
    }
    (Tag { text: &text[..end], attributes, namespaces, longest_namespace }, &text[end..])
}

fn descriptions<'a, 'i>(doc: &'a Document<'i>) -> Vec<Node<'a, 'i>> {
    doc.descendants()
        .filter(|n| n.has_tag_name((RDF, "Description")) && n.parent().is_some_and(|p| p.has_tag_name((RDF, "RDF"))))
        .collect()
}

pub fn read(text: &str) -> Result<Tags, String> { present(text).map(Tags::from) }

/// A plain property, written either as an attribute or as an element.
fn simple(d: &Node, space: &str, name: &str) -> Option<String> {
    d.attribute((space, name)).map(str::to_owned).or_else(|| {
        d.children().find(|c| c.has_tag_name((space, name))).and_then(|c| c.text()).map(|s| s.trim().to_owned())
    })
}

/// Where the picture was taken, when the packet says so and it makes sense.
pub fn spot(text: &str) -> Option<Spot> {
    const LATITUDE: &str = "GPSLatitude";
    // Most don't, and reading a packet takes time.
    if !text.contains(LATITUDE) { return None }
    let doc = parse(text).ok()?;
    let all = descriptions(&doc);
    let find = |name| all.iter().find_map(|d| simple(d, EXIF, name));
    geo::from_text(&find(LATITUDE)?, &find("GPSLongitude")?)
}

/// Every property of a packet by its name alone, with what it says.
pub(crate) fn said(text: &str) -> Result<Vec<(String, String)>, String> {
    let doc = parse(text)?;
    let mut all = vec![];
    for d in descriptions(&doc) {
        all.extend(d.attributes().filter(|a| a.namespace() != Some(RDF)).map(|a| (a.name().to_owned(), a.value().to_owned())));
        for c in d.children().filter(Node::is_element) {
            // A list or a group is said in one go.
            let words: Vec<&str> = c.descendants().filter(Node::is_text).filter_map(|t| t.text()).map(str::trim).filter(|t| !t.is_empty()).collect();
            all.push((c.tag_name().name().to_owned(), words.join(", ")));
        }
    }
    Ok(all)
}

/// The tags a packet holds. `None` means it doesn't say, unlike a rating of 0.
pub fn present(text: &str) -> Result<Change, String> {
    let doc = parse(text)?;
    let mut t = Change::default();
    for d in descriptions(&doc) {
        let simple = |name| simple(&d, XMP, name);
        if let Some(r) = simple("Rating").and_then(|s| s.parse::<f32>().ok()) { t.rating = Some(r.clamp(-1.0, 5.0) as i8) }
        if let Some(l) = simple("Label") { t.label = Some(l) }
        if let Some(s) = d.children().find(|c| c.has_tag_name((DC, "subject"))) {
            t.keywords = Some(s.descendants().filter(|n| n.has_tag_name((RDF, "li")))
                .filter_map(|n| n.text()).map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()).collect());
        }
    }
    Ok(t)
}

/// Dublin Core names and what to call them, in the order to show them.
pub const CREDITS: [(&str, &str); 4] = [("title", "Title"), ("description", "Description"), ("creator", "Creator"), ("rights", "Copyright")];

/// Title, description, creator and copyright, when the packet has them.
/// Several creators are joined; of several languages, the default one is used.
pub fn credits(text: &str) -> Result<Vec<(&'static str, String)>, String> {
    const LANG: (&str, &str) = ("http://www.w3.org/XML/1998/namespace", "lang");
    let doc = parse(text)?;
    let all = descriptions(&doc);
    Ok(CREDITS.iter().filter_map(|(name, shown)| {
        let simple = all.iter().find_map(|d| d.attribute((DC, *name))).map(str::to_owned);
        let nested = || {
            let node = all.iter().flat_map(|d| d.children()).find(|c| c.has_tag_name((DC, *name)))?;
            let items: Vec<Node> = node.descendants().filter(|n| n.has_tag_name((RDF, "li"))).collect();
            if items.is_empty() { return node.text().map(str::to_owned) }
            if *name == "creator" { return Some(items.iter().filter_map(|n| n.text()).map(str::trim).collect::<Vec<_>>().join(", ")) }
            items.iter().find(|n| n.attribute(LANG) == Some("x-default")).or(items.first())?.text().map(str::to_owned)
        };
        let value = simple.or_else(nested)?.trim().to_owned();
        (!value.is_empty()).then_some((*shown, value))
    }).collect())
}

fn escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .map(|c| match c { '&' => "&amp;".into(), '<' => "&lt;".into(), '>' => "&gt;".into(), c => c.to_string() })
        .collect()
}

pub fn edit(text: &str, change: &Change) -> Result<String, String> {
    let mut gone: Vec<(&str, &str)> = Vec::new();
    let mut add = String::new();
    if let Some(r) = change.rating {
        if !(-1..=5).contains(&r) { return Err(t("a rating is -1 to 5").into()) }
        gone.push((XMP, "Rating"));
        add += &format!("<xmp:Rating xmlns:xmp=\"{XMP}\">{r}</xmp:Rating>");
    }
    if let Some(l) = &change.label {
        gone.push((XMP, "Label"));
        if !l.is_empty() { add += &format!("<xmp:Label xmlns:xmp=\"{XMP}\">{}</xmp:Label>", escape(l)) }
    }
    if let Some(ks) = &change.keywords {
        gone.push((DC, "subject"));
        if !ks.is_empty() {
            let items: String = ks.iter().map(|k| format!("<rdf:li>{}</rdf:li>", escape(k))).collect();
            add += &format!("<dc:subject xmlns:dc=\"{DC}\" xmlns:rdf=\"{RDF}\"><rdf:Bag>{items}</rdf:Bag></dc:subject>");
        }
    }

    splice(text, &gone, add)
}

/// Which way up the picture goes, 1 to 8, if the packet says so.
pub fn orientation(text: &str) -> Option<u16> {
    if !text.contains("Orientation") { return None }
    let doc = parse(text).ok()?;
    let said = descriptions(&doc).iter().find_map(|d| simple(d, TIFF, "Orientation"));
    said?.parse().ok().filter(|o| (1..=8).contains(o))
}
pub fn with_orientation(text: &str, o: u16) -> Result<String, String> {
    splice(text, &[(TIFF, "Orientation")], format!("<tiff:Orientation xmlns:tiff=\"{TIFF}\">{o}</tiff:Orientation>"))
}

/// Takes ratings, labels and keywords out, and leaves everything else.
pub fn strip(text: &str) -> Result<String, String> { splice(text, &[(XMP, "Rating"), (XMP, "Label"), (DC, "subject")], String::new()) }

/// Cuts the `gone` properties and adds new ones to the first description.
fn splice(text: &str, gone: &[(&str, &str)], add: String) -> Result<String, String> {
    let doc = parse(text)?;
    let all = descriptions(&doc);
    let first = *all.first().ok_or(t("this XMP has no description block"))?;
    let mut cuts: Vec<(Range<usize>, String)> = Vec::new();
    for d in &all {
        for &(ns, name) in gone {
            cuts.extend(d.attributes().filter(|a| a.namespace() == Some(ns) && a.name() == name).map(|a| (a.range(), String::new())));
            cuts.extend(d.children().filter(|c| c.has_tag_name((ns, name))).map(|c| (c.range(), String::new())));
        }
    }
    // Where the first description's start tag ends.
    let r = first.range();
    if let Some(child) = first.first_child() {
        let at = child.range().start;
        cuts.push((at..at, add));
    } else if text[r.clone()].ends_with("/>") {
        let name = text[r.start + 1..].split(|c: char| c.is_whitespace() || c == '/' || c == '>').next().unwrap_or("rdf:Description");
        cuts.push((r.end - 2..r.end, format!(">{add}</{name}>")));
    } else {
        let at = r.start + text[r.clone()].rfind("</").ok_or(t("malformed description"))?;
        cuts.push((at..at, add));
    }
    cuts.sort_by_key(|(r, _)| (r.start, r.end));
    let mut out = String::with_capacity(text.len() + 256);
    let mut pos = 0;
    for (r, s) in cuts {
        if r.start < pos { continue } // inside something that is already gone
        out += &text[pos..r.start];
        out += &s;
        pos = r.end;
    }
    out += &text[pos..];
    parse(&out).map_err(|e| tr!("the change would break its XMP: {why}", why = e))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn change() -> Change {
        Change { rating: Some(4), label: Some("Red & <hot>".into()), keywords: Some(vec!["sea".into(), "a&b".into()]) }
    }
    #[test]
    fn round_trip_twice() {
        let once = edit(EMPTY, &change()).unwrap();
        let twice = edit(&once, &change()).unwrap();
        assert_eq!(once, twice);
        let t = read(&twice).unwrap();
        assert_eq!((t.rating, t.label.as_str(), t.keywords.len()), (4, "Red & <hot>", 2));
    }
    #[test]
    fn keeps_what_other_apps_wrote() {
        let src = r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><r:Description xmlns:q="http://ns.adobe.com/xap/1.0/" xmlns:z="urn:z" q:Rating="2" q:Label="Blue" z:Exposure="+0.35"/></r:RDF>"#;
        let out = edit(src, &Change { rating: Some(5), ..Default::default() }).unwrap();
        assert!(out.contains(r#"z:Exposure="+0.35""#));
        let t = read(&out).unwrap();
        assert_eq!((t.rating, t.label.as_str()), (5, "Blue"));
    }
    #[test]
    fn strip_undoes_edit() {
        assert_eq!(strip(&edit(EMPTY, &change()).unwrap()).unwrap(), EMPTY);
        assert_eq!(present(EMPTY).unwrap(), Change::default());
    }
    #[test]
    fn credits_come_from_lists_and_languages() {
        let src = r#"<r:RDF xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><r:Description xmlns:dc="http://purl.org/dc/elements/1.1/">
            <dc:title><r:Alt><r:li xml:lang="fr">Mer</r:li><r:li xml:lang="x-default">Sea</r:li></r:Alt></dc:title>
            <dc:creator><r:Seq><r:li>Ann</r:li><r:li>Bo</r:li></r:Seq></dc:creator><dc:rights><r:Alt><r:li/></r:Alt></dc:rights></r:Description></r:RDF>"#;
        assert_eq!(credits(src).unwrap(), [("Title", "Sea".to_string()), ("Creator", "Ann, Bo".into())]);
        assert!(credits(EMPTY).unwrap().is_empty());
    }
    #[test]
    fn a_tag_is_counted_the_way_a_reader_sees_it() {
        let of = |s: &str| { let (t, after) = split_tag(s); (t.attributes, t.namespaces, after.len()) };
        assert_eq!(of("<a>x"), (0, 0, 1));
        assert_eq!(of("<a xmlns='u' xmlns:b = \"=>'\" c=\"/>\"/>xy"), (3, 2, 2));
        assert_eq!(of("<a b='xmlns' xml:lang=''>"), (2, 0, 0));
        assert_eq!(split_tag("<a xmlns:b='four' c='longer'>").0.longest_namespace, 4);
        // Tags in comments and the like aren't tags.
        let hidden = "<!-- <a> --><![CDATA[ <a> ]]><?x <a> ?>".repeat(MOST_LEVELS + 1);
        assert!(check_size(&format!("<r>{hidden}</r>")).is_ok());
        for open in ["<", "<a", "<a b='", "<!--", "<?", "</"] { assert!(check_size(open).is_ok(), "damaged, not too large: {open}") }
    }
    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig { cases: 4_000, rng_seed: proptest::test_runner::RngSeed::Fixed(20261224), failure_persistence: None, ..Default::default() })]
        /// If the count missed something that the reader sees, the limits could be passed.
        #[test]
        fn nothing_the_reader_sees_goes_uncounted(parts in proptest::collection::vec(proptest::sample::select(vec![
            "<a>", "</a>", "<a/>", "<a b='1'>", "<a b=\">\" c='/>'/>", "<a xmlns:n = 'u'>", "<a\n b\t=\n'x=y'>", "<!--", "-->", "<a>", "</a>", "<![CDATA[", "]]>", "<?p", "?>", "'", "\"", "=", " ", "é", "&lt;", "</a >",
        ]), 0..14)) {
            let text = format!("<a>{}</a>", parts.concat());
            let counted = check_size(&text);
            if let Ok(doc) = Document::parse(&text) {
                let seen: Vec<_> = doc.descendants().filter(|n| n.is_element()).collect();
                let names: usize = seen.iter().map(|n| 1 + n.attributes().len()).sum();
                let levels = seen.iter().filter(|n| !text[n.range()].ends_with("/>")).map(|n| n.ancestors().filter(|a| a.is_element()).count()).max().unwrap_or(0);
                let c = counted.unwrap();
                proptest::prop_assert!(c.names == names + c.namespaces && c.levels == levels, "{:?} but {} names and {} levels in {}", c, names, levels, text);
            }
        }
    }
    #[test]
    fn a_property_inside_a_removed_one_goes_with_it() {
        let src = format!(r#"<r:RDF xmlns:r="{RDF}" xmlns:d="{DC}" xmlns:x="{XMP}"><r:Description><d:subject><r:RDF><r:Description><x:Rating>2</x:Rating></r:Description></r:RDF></d:subject></r:Description></r:RDF>"#);
        let all = Change { rating: Some(4), label: None, keywords: Some(vec!["sea".into()]) };
        let t = read(&edit(&src, &all).unwrap()).unwrap();
        assert_eq!((t.rating, t.keywords), (4, vec!["sea".to_string()]));
    }
    #[test]
    fn broken_xmp_is_refused() { assert!(edit("<oops", &change()).is_err()) }
}
