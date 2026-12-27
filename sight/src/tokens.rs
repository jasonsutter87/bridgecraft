//! Cuts a text into the parts of words that the model knows, and gives their numbers.
//! The list of them is a SentencePiece file, which is made of protocol buffers.
use crate::bad;
use std::collections::HashMap;
use std::io;

/// The model always reads this many. The rest of a longer text is left out.
pub const LENGTH: usize = 64;
/// No search is longer. Finding its parts would take too long.
const MOST_LETTERS: usize = 1000;
const END: i32 = 1;
const UNKNOWN: i32 = 3;
const NOTHING: i32 = 0;
/// Stands for a space.
const SPACE: &str = "\u{2581}";

pub struct Tokens {
    /// Parts of words. Of two that could be joined, the one with the lower number goes first.
    parts: HashMap<Box<str>, i32>,
    /// For letters that aren't among them: one for each byte.
    bytes: [i32; 256],
}

impl Tokens {
    pub fn new(file: &[u8]) -> io::Result<Tokens> {
        let mut all = Tokens { parts: HashMap::new(), bytes: [UNKNOWN; 256] };
        let (mut rest, mut id) = (file, 0);
        while !rest.is_empty() {
            let (number, value) = field(&mut rest).ok_or_else(|| bad("the list of words is damaged"))?;
            // Field 1 is one part, and the others are settings.
            let (1, Value::Bytes(part)) = (number, value) else { continue };
            all.add(part, id).ok_or_else(|| bad("the list of words is damaged"))?;
            id += 1;
        }
        if all.parts.is_empty() { return Err(bad("the list of words is empty")) }
        Ok(all)
    }

    fn add(&mut self, mut part: &[u8], id: i32) -> Option<()> {
        let (mut text, mut kind) = ("", 1);
        while !part.is_empty() {
            match field(&mut part)? {
                (1, Value::Bytes(b)) => text = std::str::from_utf8(b).ok()?,
                (3, Value::Number(n)) => kind = n,
                _ => {}
            }
        }
        match kind {
            1 => { self.parts.insert(text.into(), id); }
            // "<0x41>"
            6 => self.bytes[u8::from_str_radix(text.strip_prefix("<0x")?.strip_suffix('>')?, 16).ok()? as usize] = id,
            // Marks such as the end of a text. Nobody can type one: it is read letter by letter.
            _ => {}
        }
        Some(())
    }

    /// A text as the model wants it: small letters, single spaces, an end, and nothing after that.
    pub fn numbers(&self, text: &str) -> Vec<i32> {
        let tidy = text.to_lowercase().split_whitespace().collect::<Vec<_>>().join(SPACE);
        let mut out = self.cut(&tidy.chars().take(MOST_LETTERS).collect::<String>());
        out.truncate(LENGTH - 1);
        out.push(END);
        out.resize(LENGTH, NOTHING);
        out
    }

    /// Begins with single letters, and joins the two that go first until none can be joined.
    fn cut(&self, text: &str) -> Vec<i32> {
        // Where each part begins and ends in the text. The bytes of an unknown letter are never joined.
        let mut parts: Vec<(usize, usize, Option<i32>)> = text.char_indices().map(|(i, c)| { let end = i + c.len_utf8(); (i, end, self.parts.get(&text[i..end]).copied()) }).collect();
        let joined = |a: &(usize, usize, Option<i32>), b: &(usize, usize, Option<i32>)| { a.2.and(b.2)?; self.parts.get(&text[a.0..b.1]).copied() };
        // For each part, what it would be together with the next one.
        let mut pairs: Vec<Option<i32>> = parts.windows(2).map(|p| joined(&p[0], &p[1])).collect();
        while let Some((id, at)) = pairs.iter().enumerate().filter_map(|(at, id)| Some(((*id)?, at))).min() {
            parts[at] = (parts[at].0, parts[at + 1].1, Some(id));
            parts.remove(at + 1);
            pairs.remove(at);
            if at > 0 { pairs[at - 1] = joined(&parts[at - 1], &parts[at]) }
            if at < pairs.len() { pairs[at] = joined(&parts[at], &parts[at + 1]) }
        }
        parts.into_iter().flat_map(|(from, to, id)| match id {
            Some(id) => vec![id],
            None => text.as_bytes()[from..to].iter().map(|b| self.bytes[*b as usize]).collect(),
        }).collect()
    }
}

enum Value<'a> { Number(u64), Bytes(&'a [u8]), Other }

/// Takes one field off the front. `None` if it is cut off or of a kind that isn't used any more.
fn field<'a>(rest: &mut &'a [u8]) -> Option<(u64, Value<'a>)> {
    let key = number(rest)?;
    let value = match key & 7 {
        0 => Value::Number(number(rest)?),
        1 => { take(rest, 8)?; Value::Other }
        2 => { let len = number(rest)?; Value::Bytes(take(rest, len.try_into().ok()?)?) }
        5 => { take(rest, 4)?; Value::Other }
        _ => return None,
    };
    Some((key >> 3, value))
}
fn take<'a>(rest: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
    let (taken, left) = rest.split_at_checked(len)?;
    *rest = left;
    Some(taken)
}
/// Seven bits in each byte. The highest one says that more follow.
fn number(rest: &mut &[u8]) -> Option<u64> {
    let mut n = 0;
    for shift in (0..64).step_by(7) {
        let b = take(rest, 1)?[0];
        n |= ((b & 0x7f) as u64) << shift;
        if b < 0x80 { return Some(n) }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// A small list, written as SentencePiece does: the text, a score that isn't needed, and the kind.
    fn list(parts: &[(&str, u8)]) -> Vec<u8> {
        parts.iter().flat_map(|(text, kind)| {
            let mut p = vec![0x0a, text.len() as u8];
            p.extend(text.as_bytes());
            p.extend([0x15, 0, 0, 0, 0, 0x18, *kind]);
            [vec![0x0a, p.len() as u8], p].concat()
        }).chain([0x12, 2, 0x18, 2]).collect()
    }
    fn small() -> Tokens {
        Tokens::new(&list(&[("<pad>", 3), ("<eos>", 3), ("<bos>", 3), ("<unk>", 2), ("<0x21>", 6), ("<0xC3>", 6),
            ("og", 1), ("do", 1), ("dog", 1), ("▁dog", 1), ("a", 1), ("d", 1), ("g", 1), ("o", 1), ("▁", 1), ("<", 1), (">", 1), ("e", 1), ("s", 1), ("a!", 1)])).unwrap()
    }
    fn used(t: &Tokens, text: &str) -> Vec<i32> { let n = t.numbers(text); assert_eq!(n.len(), LENGTH); let end = n.iter().position(|i| *i == END).unwrap(); assert!(n[end + 1..].iter().all(|i| *i == 0)); n[..end].to_vec() }

    #[test]
    fn the_part_with_the_lowest_number_is_joined_first() {
        let t = small();
        // "og" before "do", then both with what is beside them.
        assert_eq!(used(&t, "dog"), [8]);
        assert_eq!(used(&t, "a dog"), [10, 9]);
        assert_eq!(used(&t, "dodog"), [7, 8]);
        assert_eq!(used(&t, "gg"), [12, 12]);
    }

    #[test]
    fn capitals_and_spaces_make_no_difference() {
        let t = small();
        assert_eq!(used(&t, "  A \t\n  DOG "), used(&t, "a dog"));
        assert_eq!((used(&t, ""), used(&t, "  \n ")), (vec![], vec![]));
    }

    #[test]
    fn unknown_letters_become_bytes_and_are_never_joined() {
        let t = small();
        // "ã" is C3 A3, and A3 isn't in this list.
        assert_eq!(used(&t, "aã"), [10, 5, UNKNOWN]);
        // "a!" is there, but "!" alone only as a byte.
        assert_eq!(used(&t, "a!"), [10, 4]);
    }

    #[test]
    fn marks_can_not_be_typed() { assert_eq!(used(&small(), "<eos>"), [15, 17, 13, 18, 16]) }

    #[test]
    fn long_texts_are_cut_and_take_no_time() {
        let t = small();
        let n = t.numbers(&"dog a ".repeat(200_000));
        assert_eq!((n.len(), n[LENGTH - 1]), (LENGTH, END));
    }

    #[test]
    fn a_damaged_list_is_refused() {
        let whole = list(&[("ab", 1), ("<0x41>", 6)]);
        assert!(Tokens::new(&whole).is_ok());
        for bad in [&[][..], &whole[..5], &[0x0a, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f], &[0x0b], &[0xff; 30], &list(&[("<0xzz>", 6)])] { assert!(Tokens::new(bad).is_err(), "{bad:?}") }
    }

    proptest! {
        #[test]
        fn any_list_and_any_text_come_to_an_end(file in proptest::collection::vec(any::<u8>(), 0..300), text in ".{0,200}") {
            let _ = Tokens::new(&file);
            prop_assert_eq!(small().numbers(&text).len(), LENGTH);
        }
    }
}
