# Libraries that we had to change

`zbus` is [zbus 5.19.0](https://crates.io/crates/zbus/5.19.0), under its own MIT licence, with one small change:
[zbus.patch](zbus.patch). BridgeCraft uses it on Linux only, to talk to screen readers.

- **Why:** a message with a field or flag that zbus didn't know cut the program off from D-Bus, and so from the screen reader
  ([RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724)). The fix is only in zbus 6.9, and egui's AccessKit still
  needs zbus 5
- **What:** it ignores them now, as the D-Bus specification asks, like zbus 6.9 does
- **How to check:** `packaging/vendored.py` downloads the published library and says whether anything else is different. GitHub does
  that for every change
- **Until when:** once [AccessKit](https://github.com/AccessKit/accesskit/issues/881) and egui use zbus 6.9 or later, take out this
  folder, the end of `Cargo.toml`, `packaging/vendored.py` and its step in `ci.yml`. Keep `app/src/tests/dbus.rs`
