//! Linux talks to screen readers over D-Bus. Its messages may have fields and flags that are newer than our
//! library, which has to leave them out. zbus 5 gave up the whole connection instead (RUSTSEC-2026-0724), so
//! vendor/zbus is a copy that doesn't. This also notices if that copy is no longer the one in use.
use zbus::message::Message;
use zbus::zvariant::{serialized::{Context, Data}, LE};

/// A call of "m" at "/", as it comes from another program, with one more field and these flags.
fn message(flags: u8, code: u8, value: &[u8]) -> zbus::Result<Message> {
    let mut fields = vec![1, 1, b'o', 0, 1, 0, 0, 0, b'/', 0, 0, 0, 0, 0, 0, 0];
    fields.extend([3, 1, b's', 0, 1, 0, 0, 0, b'm', 0, 0, 0, 0, 0, 0, 0]);
    fields.push(code);
    fields.extend(value);
    let mut all = vec![b'l', 1, flags, 1, 0, 0, 0, 0, 7, 0, 0, 0];
    all.extend((fields.len() as u32).to_le_bytes());
    all.extend(&fields);
    all.resize(all.len().next_multiple_of(8), 0);
    // SAFETY: it only asks for bytes that are a message, and says so if they aren't.
    unsafe { Message::from_bytes(Data::new(all, Context::new_dbus(LE, 0))) }
}
const NUMBER: &[u8] = &[1, b'u', 0, 5, 0, 0, 0];

#[test]
fn what_is_newer_than_our_library_is_left_out() {
    for (flags, code, value) in [(0, 10, NUMBER), (0, 200, NUMBER), (0, 255, NUMBER), (0x08, 10, NUMBER), (0xf8, 9, NUMBER)] {
        let m = message(flags, code, value).unwrap_or_else(|e| panic!("flags {flags}, field {code}: {e}"));
        assert_eq!((m.header().member().unwrap().as_str(), m.header().path().unwrap().as_str(), m.header().primary().serial_num().get()), ("m", "/", 7));
    }
    // The flags that it knows are still there.
    assert!(message(0x09, 10, NUMBER).unwrap().header().primary().flags().contains(zbus::message::Flags::NoReplyExpected));
}

#[test]
fn what_is_wrong_is_still_refused() {
    // Field 0 is never right, a known one has to be of its own kind, and none may be cut off.
    for (code, value) in [(0, NUMBER), (7, NUMBER), (10, &NUMBER[..5]), (10, &[1, b'?', 0, 5, 0, 0, 0][..])] { assert!(message(0, code, value).is_err(), "field {code} {value:?}") }
}
