//! The only way from here to the internet. The street map uses it, which is off until
//! someone turns it on, and so do updates, which can be turned off, and the download for
//! searching by what's in photos, when someone turns that on. A room to review in has its own way (room/src/line.rs), when someone starts one or joins one.
use crate::lang::t;
use std::io::Read;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

const WHO_WE_ARE: &str = concat!("BridgeCraft/", env!("CARGO_PKG_VERSION"), " (+https://github.com/jasonsutter87/bridgecraft)");
/// GitHub, and where it keeps the files of releases.
const GITHUB: [&str; 3] = ["github.com", "objects.githubusercontent.com", "release-assets.githubusercontent.com"];

/// Goes only to HTTPS addresses, never follows one address to another, and says nothing
/// about the person: only the name and version of the app.
pub fn agent(accept: &str, longest: Duration) -> ureq::Agent {
    const CONNECT: Duration = Duration::from_secs(10);
    let trusted: Vec<_> = rustls_native_certs::load_native_certs().certs.iter().map(|c| ureq::tls::Certificate::from_der(c).to_owned()).collect();
    // Set aside by its makers for having no post-quantum keys. That guards secrets for
    // decades; what is fetched here is public, and the other choice is a large library in C.
    #[allow(deprecated)]
    let locks = rustls::crypto::ring::default_provider();
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::new_with_certs(&trusted))
        .unversioned_rustls_crypto_provider(Arc::new(locks)).build();
    ureq::Agent::config_builder().tls_config(tls).https_only(!cfg!(feature = "test-updates")).max_redirects(0).http_status_as_error(false)
        .timeout_global(Some(longest)).timeout_connect(Some(CONNECT)).user_agent(WHO_WE_ARE).accept(accept)
        .max_idle_connections_per_host(2).build().new_agent()
}

/// A file of at most this many bytes.
pub fn from_github(url: &str, most: u64) -> Result<Vec<u8>, String> {
    answer(url, 0)?.body_mut().with_config().limit(most).read_to_vec().map_err(|_| cut_off())
}

/// A large file in pieces, without the first `from` bytes, which are here already. `each` says when to stop.
pub fn pieces_from_github(url: &str, from: u64, each: &mut dyn FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> {
    let mut r = answer(url, from)?;
    // Without this, it is the whole file after all.
    let skip = if r.status().as_u16() == 206 { 0 } else { from };
    in_pieces(r.body_mut().as_reader(), skip, each)
}

fn in_pieces(mut body: impl Read, mut skip: u64, each: &mut dyn FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> {
    const PIECE: usize = 256 * 1024;
    let mut piece = vec![0; PIECE];
    loop {
        let n = match body.read(&mut piece) { Ok(0) => return Ok(()), Ok(n) => n, Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue, Err(_) => return Err(cut_off()) };
        let known = skip.min(n as u64);
        skip -= known;
        if n as u64 > known { each(&piece[known as usize..n])? }
    }
}

fn cut_off() -> String { t("the download was cut off or is too large").into() }

/// GitHub sends us on to where it keeps a file.
fn answer(url: &str, from: u64) -> Result<ureq::http::Response<ureq::Body>, String> {
    const LONGEST: Duration = Duration::from_secs(15 * 60);
    const MOST_HOPS: usize = 5;
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    let agent = AGENT.get_or_init(|| agent("*/*", LONGEST));
    let mut url = url.to_owned();
    for _ in 0..MOST_HOPS {
        if !is_github(&url) { return Err(t("the download was sent to another site").into()) }
        let mut q = agent.get(&url);
        if from > 0 { q = q.header("Range", format!("bytes={from}-")) }
        let r = q.call().map_err(|_| t("GitHub can't be reached now"))?;
        match r.status().as_u16() {
            200 => return Ok(r),
            206 if from > 0 => return Ok(r),
            301 | 302 | 303 | 307 | 308 => url = r.headers().get("location").and_then(|v| v.to_str().ok()).ok_or_else(|| t("GitHub gave an odd answer"))?.into(),
            404 => return Err(t("there is nothing to download yet").into()),
            _ => return Err(t("GitHub gave an odd answer").into()),
        }
    }
    Err(t("GitHub gave an odd answer").into())
}

fn is_github(url: &str) -> bool {
    if cfg!(feature = "test-updates") && url.starts_with("http://127.0.0.1:") { return true }
    // The whole name up to the first slash, so no other port, name or password fits in.
    url.strip_prefix("https://").and_then(|u| u.split_once('/')).is_some_and(|(host, _)| GITHUB.contains(&host))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_github_is_asked() {
        for yes in ["https://github.com/a/b", "https://release-assets.githubusercontent.com/x?y=1"] { assert!(is_github(yes), "{yes}") }
        for no in ["http://github.com/a", "https://github.com", "https://github.com.evil.com/", "https://github.com@evil.com/", "https://evil.com/github.com/", "https://github.com:444/a", "https://raw.githubusercontent.com/a",
            "https://evilgithub.com/a", "file:///a", "//github.com/a", "/a", "", "HTTPS://github.com/a", "https://github.com\\@evil.com/"] { assert!(!is_github(no), "{no}") }
        assert_eq!(from_github("https://example.com/x", 1), Err("the download was sent to another site".into()));
    }

    #[test]
    fn only_https_is_used() {
        assert!(matches!(agent("*/*", Duration::from_secs(5)).get("http://127.0.0.1:1/").call(), Err(ureq::Error::RequireHttpsOnly(_))));
    }

    /// For packaging/test-offline.sh, which cuts this program off and wants to see that.
    #[test]
    #[ignore]
    fn the_internet_is_there() {
        use std::net::{TcpStream, ToSocketAddrs};
        // Without a name to look up too, in case only that fails.
        let named = "github.com:443".to_socket_addrs().map(Iterator::collect::<Vec<_>>).unwrap_or_default();
        let all = named.into_iter().chain(["1.1.1.1:443".parse().unwrap(), "8.8.8.8:443".parse().unwrap()]);
        assert!(all.into_iter().any(|a| TcpStream::connect_timeout(&a, Duration::from_secs(5)).is_ok()), "nobody answers");
    }

    #[test]
    fn a_server_that_starts_over_gives_no_byte_twice() {
        let all: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        for skip in [0, 1, 300_000, 700_000] {
            let mut got = vec![];
            in_pieces(&all[..], skip, &mut |p| { got.extend_from_slice(p); Ok(()) }).unwrap();
            assert!(got == all[skip as usize..], "{skip}");
        }
        assert_eq!(in_pieces(&all[..], 0, &mut |_| Err("stop".into())), Err("stop".into()));
    }

    #[test]
    fn nothing_else_uses_the_network() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let (mut folders, mut files) = (["core/src", "app/src", "mcp/src", "room/src", "sight/src"].map(|p| root.join(p)).to_vec(), 0);
        while let Some(d) = folders.pop() {
            for f in std::fs::read_dir(d).unwrap().map(|f| f.unwrap().path()).filter(|f| !f.ends_with("net.rs") && !f.ends_with("app/src/streets.rs") && !f.ends_with("room/src/line.rs") && !f.ends_with("room/src/relay.rs")) {
                if f.is_dir() { folders.push(f); continue }
                let text = std::fs::read_to_string(&f).unwrap();
                for way in ["ureq", "TcpStream", "UdpSocket", "to_socket_addrs", "rustls"] { assert!(!text.contains(way), "{way} in {}", f.display()) }
                files += 1;
            }
        }
        assert!(files > 50, "{files}");
    }
}
