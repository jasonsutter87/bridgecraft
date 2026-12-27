//! Colour profiles without what they say about anyone. A profile can hold the name of a person,
//! a studio or a computer, when it was made, and anything else in parts of its own. Only the
//! numbers that say how to read the colours are taken over, into a new profile.
//!
//! Source: ICC.1:2022, sections 7 (header and tags) and 10 (the types of tags), and ICC.1:2001-04
//! for how version 2 writes a description.
use std::collections::HashMap;
use std::rc::Rc;

const HEADER: usize = 128;
const ROW: usize = 12;
/// What turns the numbers of a picture into colours.
const NEEDED: [&[u8; 4]; 25] = [b"rXYZ", b"gXYZ", b"bXYZ", b"rTRC", b"gTRC", b"bTRC", b"kTRC", b"wtpt", b"bkpt", b"chad", b"lumi", b"cicp", b"gamt",
    b"A2B0", b"A2B1", b"A2B2", b"B2A0", b"B2A1", b"B2A2", b"D2B0", b"D2B1", b"D2B2", b"B2D0", b"B2D1", b"B2D2"];
/// Each profile must have these two texts, so they say the same for everyone.
/// Of a camera, a screen, a printer, a link, a colour space, or an effect.
const KINDS: [&[u8; 4]; 6] = [b"scnr", b"mntr", b"prtr", b"link", b"spac", b"abst"];
const LIGHTS: [&[u8; 4]; 2] = [b"XYZ ", b"Lab "];
const NAME: &str = "Color profile";
const RIGHTS: &str = "None";

fn number(b: &[u8], at: usize) -> Option<usize> { Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize) }

/// Each tag's name and what it holds.
fn tags(b: &[u8]) -> Option<Vec<([u8; 4], &[u8])>> {
    const MOST: usize = 200;
    let n = number(b, HEADER).filter(|n| *n <= MOST)?;
    (0..n).map(|i| {
        let row = b.get(HEADER + 4 + i * ROW..)?.get(..ROW)?;
        let (at, len) = (number(row, 4)?, number(row, 8)?);
        Some((row[..4].try_into().ok()?, b.get(at..at.checked_add(len)?)?))
    }).collect()
}

/// As much of it as its type has a use for: more could be anything.
fn exact(held: &[u8]) -> Option<&[u8]> {
    let short = |at: usize| Some(u16::from_be_bytes(held.get(at..at + 2)?.try_into().ok()?) as usize);
    let len = match held.get(..4)? {
        b"XYZ " => 20,
        b"curv" => number(held, 8)?.checked_mul(2)?.checked_add(12)?,
        b"para" => 12 + 4 * *[1, 3, 4, 5, 7].get(short(8)?)?,
        b"sf32" => 8 + 9 * 4,
        b"cicp" => 12,
        // Tables, which can be built in many ways.
        b"mft1" | b"mft2" => {
            let (i, o, g) = (*held.get(8)? as usize, *held.get(9)? as usize, *held.get(10)? as usize);
            let table = g.checked_pow(i as u32)?.checked_mul(o)?;
            if held[3] == b'1' { table.checked_add(48 + 256 * (i + o))? } else { table.checked_add(short(48)? * i + short(50)? * o)?.checked_mul(2)?.checked_add(52)? }
        }
        b"mAB " | b"mBA " | b"mpet" => held.len(),
        _ => return None,
    };
    held.get(..len)
}

/// None if it can't be understood, and then no program could use it either.
pub fn plain(b: &[u8]) -> Option<Vec<u8>> {
    if b.get(36..40)? != b"acsp" { return None }
    let is_new = b[8] >= 4;
    if !KINDS.contains(&b.get(12..16)?.try_into().ok()?) || !LIGHTS.contains(&b.get(20..24)?.try_into().ok()?) { return None }
    let mut left = b.len() * 2;
    let mut all: Vec<([u8; 4], Rc<[u8]>)> = vec![(*b"desc", description(is_new).into()), (*b"cprt", rights(is_new).into())];
    // Often several point at one place, such as the curves of red, green and blue. That one counts,
    // and is copied, once.
    let mut places: HashMap<(usize, usize), Rc<[u8]>> = HashMap::new();
    for (name, held) in tags(b)? {
        if !NEEDED.contains(&&name) || all.iter().any(|a| a.0 == name) { continue }
        let held = exact(held)?;
        let place = (held.as_ptr() as usize, held.len());
        if let Some(known) = places.get(&place) { all.push((name, known.clone())); continue }
        // Places that only overlap could add up to anything.
        left = left.checked_sub(held.len())?;
        let mut held = held.to_vec();
        // Four bytes that nobody reads.
        held.get_mut(4..8)?.fill(0);
        let held: Rc<[u8]> = held.into();
        places.insert(place, held.clone());
        all.push((name, held));
    }
    if all.len() == 2 { return None }
    let mut head = vec![0; HEADER];
    // Version, class, the two colour spaces, the mark, how to fit colours, and the light.
    for r in [8..10, 12..24, 36..40, 67..68] { head[r.clone()].copy_from_slice(&b[r]) }
    // The light is the same in every profile.
    head[68..80].copy_from_slice(&[0, 0, 0xF6, 0xD6, 0, 1, 0, 0, 0, 0, 0xD3, 0x2D]);
    // A date that says nothing: the first day of 2000.
    head[24..36].copy_from_slice(&[7, 208, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
    let (mut rows, mut body) = ((all.len() as u32).to_be_bytes().to_vec(), vec![]);
    let start = HEADER + 4 + all.len() * ROW;
    // Equal ones can also be in several places.
    let mut known: HashMap<Rc<[u8]>, usize> = HashMap::new();
    for (name, held) in all {
        let len = held.len() as u32;
        let at = *known.entry(held).or_insert_with_key(|held| {
            let at = start + body.len();
            body.extend(&held[..]);
            body.resize(body.len().next_multiple_of(4), 0);
            at
        });
        rows.extend([name, (at as u32).to_be_bytes(), len.to_be_bytes()].concat());
    }
    let mut out = [head, rows, body].concat();
    let len = out.len() as u32;
    out[..4].copy_from_slice(&len.to_be_bytes());
    Some(out)
}

fn description(is_new: bool) -> Vec<u8> {
    if is_new { return words(NAME) }
    let len = NAME.len() as u32 + 1;
    // After the plain text come the same in Unicode and for old Macs, both empty.
    [&b"desc\0\0\0\0"[..], &len.to_be_bytes(), NAME.as_bytes(), &[0; 1 + 4 + 4 + 2 + 1 + 67]].concat()
}
fn rights(is_new: bool) -> Vec<u8> { if is_new { words(RIGHTS) } else { [&b"text\0\0\0\0"[..], RIGHTS.as_bytes(), &[0]].concat() } }
/// How version 4 writes text: here in one language.
fn words(text: &str) -> Vec<u8> {
    let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    [&b"mluc\0\0\0\0"[..], &1u32.to_be_bytes(), &12u32.to_be_bytes(), b"enUS", &(wide.len() as u32).to_be_bytes(), &28u32.to_be_bytes(), &wide].concat()
}

/// What it calls itself.
pub fn name(b: &[u8]) -> Option<String> {
    let held = tags(b)?.into_iter().find(|t| t.0 == *b"desc")?.1;
    match held.get(..4)? {
        b"desc" => Some(String::from_utf8_lossy(held.get(12..)?.get(..number(held, 8)?)?).trim_end_matches('\0').into()),
        b"mluc" => {
            let wide = held.get(number(held, 24)?..)?.get(..number(held, 20)?)?;
            Some(String::from_utf16_lossy(&wide.as_chunks().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>()))
        }
        _ => None,
    }
}
