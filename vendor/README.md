# Libraries that we had to change

On Linux, BridgeCraft talks to screen readers through [AccessKit](https://github.com/AccessKit/accesskit), which egui uses. The
published one needs zbus 5, and with it `zvariant` and `zbus_names`, which nobody looks after any more
([RUSTSEC-2026-0370](https://rustsec.org/advisories/RUSTSEC-2026-0370)). They became part of zbus 6. So these are here until AccessKit
uses it:

| Folder | From | Licence |
|---|---|---|
| `accesskit_unix` | [0.24.2](https://crates.io/crates/accesskit_unix/0.24.2) | MIT or Apache 2.0 |
| `accesskit_atspi_common` | [0.21.2](https://crates.io/crates/accesskit_atspi_common/0.21.2) | MIT or Apache 2.0 |
| `atspi`, `atspi-common`, `atspi-proxies` | [commit f17d933](https://github.com/odilia-app/atspi/commit/f17d9336d570e04059874953deec0dd44091d7ee), which uses zbus 6 and isn't published yet | MIT or Apache 2.0 |

- **What is different:** [changes.patch](changes.patch). AccessKit's two use zbus 6, after
  [Domen Kožar's change](https://github.com/domenkozar/accesskit/commit/65c40700ac3de96a5e1964689ea94445fa43d7d9) for an earlier version.
  The other three only have a `Cargo.toml` that works outside of their own repository
- **How to check:** `packaging/vendored.py` downloads the originals and says whether anything else is different. GitHub does that for
  every change
- **Until when:** once [AccessKit](https://github.com/AccessKit/accesskit/issues/881) and egui use zbus 6.9 or later, take out this
  folder, the end of `Cargo.toml`, `packaging/vendored.py` and its step in `ci.yml`. Keep `app/src/tests/dbus.rs`
