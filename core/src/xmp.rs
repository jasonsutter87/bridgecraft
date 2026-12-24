//! Reading and editing XMP packets (ISO 16684-1).
//!
//! Edits are spliced into the original text, so properties written by other
//! apps, develop settings included, survive byte for byte. A packet we cannot
//! parse is an error: it is never replaced with a fresh one.
use roxmltree::{Document, Node};
use std::ops::Range;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XMP: &str = "http://ns.adobe.com/xap/1.0/";
const DC: &str = "http://purl.org/dc/elements/1.1/";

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

fn descriptions<'a, 'i>(doc: &'a Document<'i>) -> Vec<Node<'a, 'i>> {
    doc.descendants()
        .filter(|n| n.has_tag_name((RDF, "Description")) && n.parent().is_some_and(|p| p.has_tag_name((RDF, "RDF"))))
        .collect()
}

pub fn read(text: &str) -> Result<Tags, String> { present(text).map(Tags::from) }

/// The tags a packet holds. `None` means it doesn't say, unlike a rating of 0.
pub fn present(text: &str) -> Result<Change, String> {
    let doc = Document::parse(text).map_err(|e| format!("unreadable XMP: {e}"))?;
    let mut t = Change::default();
    for d in descriptions(&doc) {
        let simple = |name: &str| {
            d.attribute((XMP, name)).map(str::to_owned).or_else(|| {
                d.children().find(|c| c.has_tag_name((XMP, name))).and_then(|c| c.text()).map(|s| s.trim().to_owned())
            })
        };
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
    let doc = Document::parse(text).map_err(|e| format!("unreadable XMP: {e}"))?;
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
        if !(-1..=5).contains(&r) { return Err("a rating is -1 to 5".into()) }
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

/// Takes ratings, labels and keywords out, and leaves everything else.
pub fn strip(text: &str) -> Result<String, String> { splice(text, &[(XMP, "Rating"), (XMP, "Label"), (DC, "subject")], String::new()) }

/// Cuts the `gone` properties and adds new ones to the first description.
fn splice(text: &str, gone: &[(&str, &str)], add: String) -> Result<String, String> {
    let doc = Document::parse(text).map_err(|e| format!("unreadable XMP: {e}"))?;
    let all = descriptions(&doc);
    let first = *all.first().ok_or("this XMP has no description block")?;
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
        let at = r.start + text[r.clone()].rfind("</").ok_or("malformed description")?;
        cuts.push((at..at, add));
    }
    cuts.sort_by_key(|(r, _)| (r.start, r.end));
    let mut out = String::with_capacity(text.len() + 256);
    let mut pos = 0;
    for (r, s) in cuts {
        out += &text[pos..r.start];
        out += &s;
        pos = r.end;
    }
    out += &text[pos..];
    Document::parse(&out).map_err(|e| format!("edit would break the XMP: {e}"))?;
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
    fn broken_xmp_is_refused() { assert!(edit("<oops", &change()).is_err()) }
}
