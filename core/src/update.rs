//! What may take the place of this copy of BridgeCraft. Nothing here asks the
//! network: the window fetches, and what it hands over could be from anyone.
//! docs/UPDATES.md says what is promised, docs/SIGNING.md how the keys are used.
//!
//! `update.json` names the newest version and its packages. It is signed, and holds
//! the signature of each package, so a package is only taken together with its own
//! version, name and size.
use crate::words::t;
use crate::{files, fsutil};
use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

pub mod archive;
pub mod listed;
pub mod place;

const PRODUCT: &str = "BridgeCraft";
pub const MANIFEST: &str = "update.json";
pub const MANIFEST_SIGNATURE: &str = "update.json.minisig";
pub const MOST_MANIFEST: u64 = 64 * 1024;
const MOST_PACKAGE: u64 = 300 * 1024 * 1024;

/// What this copy runs on, if it can update itself there.
pub const PLATFORM: Option<&str> = if cfg!(target_os = "macos") { Some("mac-universal") } else if cfg!(all(windows, target_arch = "x86_64")) { Some("windows-x64") } else { None };

/// "1.2.3" and nothing else. Versions for testing are never offered.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(try_from = "String", into = "String")]
pub struct Version([u32; 3]);
impl Version {
    pub fn of_this_app() -> Version { env!("CARGO_PKG_VERSION").to_owned().try_into().expect("the version in Cargo.toml has three numbers") }
}
impl TryFrom<String> for Version {
    type Error = String;
    fn try_from(s: String) -> Result<Version, String> {
        let v = s.split('.').map(|n| n.parse().ok()).collect::<Option<Vec<u32>>>().and_then(|n| n.try_into().ok()).map(Version);
        // Written the one usual way: "+1.02.3" is refused.
        v.filter(|v| v.to_string() == s).ok_or_else(|| t("it has an odd version").into())
    }
}
impl From<Version> for String { fn from(v: Version) -> String { v.to_string() } }
impl fmt::Display for Version { fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { let [a, b, c] = self.0; write!(f, "{a}.{b}.{c}") } }

/// The owner signs with the main key. The spare is for when that one is lost or stolen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signer { Main, Spare }

/// A public key, and how it is written.
type Key = (String, PublicKey);
#[derive(Clone)]
pub struct Keys { main: Key, spare: Key }
impl Keys {
    /// None until the owner has put in both, and then nothing is ever asked for.
    pub fn built_in() -> Option<Keys> { Keys::read(include_str!("../keys/main.pub"), include_str!("../keys/spare.pub")) }
    /// From two files that packaging/make-key.sh made.
    pub fn read(main: &str, spare: &str) -> Option<Keys> {
        let key = |text: &str| { let line = text.lines().nth(1)?.trim(); Some((line.to_owned(), PublicKey::from_base64(line).ok()?)) };
        let (main, spare) = (key(main)?, key(spare)?);
        (main.0 != spare.0).then_some(Keys { main, spare })
    }
    fn signer(&self, bytes: &[u8], signature: &str) -> Option<Signer> {
        let signature = Signature::decode(signature).ok()?;
        [(Signer::Main, &self.main), (Signer::Spare, &self.spare)].into_iter().find(|(_, k)| k.1.verify(bytes, &signature, false).is_ok()).map(|(s, _)| s)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Package { pub name: String, pub size: u64, pub signature: String }

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub product: String,
    pub version: Version,
    /// Older copies than this can't go to `version` by themselves.
    pub from: Version,
    pub packages: BTreeMap<String, Package>,
}

/// A manifest that one of our keys signed.
#[derive(Clone, Debug)]
pub struct Signed { pub manifest: Manifest, pub signer: Signer }
impl Signed {
    pub fn open(manifest: &[u8], signature: &[u8], keys: &Keys) -> Result<Signed, String> {
        let signature = std::str::from_utf8(signature).map_err(|_| not_signed())?;
        // Before anything in it is looked at.
        let signer = keys.signer(manifest, signature).ok_or(not_signed())?;
        let manifest: Manifest = serde_json::from_slice(manifest).map_err(|_| t("it can't be read"))?;
        if manifest.product != PRODUCT { return Err(t("it is for another app").into()) }
        Ok(Signed { manifest, signer })
    }

    /// What this means for a copy of version `now`.
    pub fn news(&self, now: Version, platform: Option<&str>) -> Result<News, String> {
        let m = &self.manifest;
        if m.version <= now { return Ok(News::None) }
        let package = platform.filter(|_| now >= m.from).and_then(|p| Some((p, m.packages.get(p)?)));
        let Some((platform, p)) = package else { return Ok(News::ByHand(m.version)) };
        if p.name != package_name(m.version, platform) { return Err(t("its package has the wrong name").into()) }
        if p.size == 0 || p.size > MOST_PACKAGE { return Err(t("its package has an odd size").into()) }
        Ok(News::Offer(Offer { version: m.version, package: p.clone(), signer: self.signer }))
    }
}
fn not_signed() -> &'static str { t("it isn't signed by the makers of BridgeCraft") }

pub fn package_name(v: Version, platform: &str) -> String { format!("{PRODUCT}-{v}-{platform}.update.tar.gz") }

#[derive(Clone, Debug)]
pub enum News { None, ByHand(Version), Offer(Offer) }

/// A newer version that this copy can go to.
#[derive(Clone, Debug)]
pub struct Offer { pub version: Version, pub package: Package, signer: Signer }
impl Offer {
    /// Whether these bytes are the package that was offered.
    pub fn check(&self, bytes: &[u8], keys: &Keys) -> Result<(), String> {
        if bytes.len() as u64 != self.package.size { return Err(t("the download has the wrong size").into()) }
        if keys.signer(bytes, &self.package.signature) != Some(self.signer) { return Err(t("the download isn't signed by the makers of BridgeCraft").into()) }
        Ok(())
    }
}

/// The newest version each key has signed, as far as this computer knows. Someone who
/// holds an update back can't show an older one instead. Keys that were replaced don't count.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Seen(BTreeMap<String, Version>);
impl Seen {
    pub fn read(file: &Path) -> Seen { files::read(file, MOST_MANIFEST).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default() }

    /// Notes a version, unless a newer one was seen. The spare key doesn't care what the main
    /// one signed: whoever stole that could sign version 999 to keep every real one out.
    pub fn take(&mut self, s: &Signed, keys: &Keys) -> Result<(), String> {
        let (v, main, spare) = (s.manifest.version, self.0.get(&keys.main.0), self.0.get(&keys.spare.0));
        let (key, newest) = match s.signer { Signer::Main => (&keys.main.0, main.max(spare)), Signer::Spare => (&keys.spare.0, spare) };
        if newest.is_some_and(|n| v < *n) { return Err(t("it is older than one that was here before").into()) }
        self.0.insert(key.clone(), v);
        Ok(())
    }
    pub fn save(&self, file: &Path) -> std::io::Result<()> { fsutil::replace_private(file, &serde_json::to_vec(self)?) }
}
