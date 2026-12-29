//! Whether a path is on another computer: SMB/CIFS, NFS and the like. Every open and
//! stat on a network share costs a round trip, so previews, tag reading and folder
//! watching treat such paths more carefully than a local disk.
//!
//! Each system answers in its own way: Linux reads its mount table
//! (`/proc/self/mounts`), macOS says in its list of mounts which are local, and
//! Windows knows by the path (a UNC name) or the drive type. The parsing helpers are
//! pure, so the table formats can be tested on any system.

use std::path::{Path, PathBuf};

/// Filesystems whose contents live on another computer, as mount tables name them.
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
const NETWORK: &[&str] = &[
    "9p", "afp", "afpfs", "ceph", "cifs", "davfs", "davfs2", "fuse.ceph", "fuse.davfs", "fuse.davfs2",
    "fuse.glusterfs", "fuse.nfs", "fuse.rclone", "fuse.sshfs", "fuse.smbnetfs", "glusterfs", "ncpfs",
    "nfs", "nfs4", "rclone", "smb3", "smbfs", "smbnetfs", "sshfs", "webdav", "webdavs",
];

/// Whether a filesystem type names a network filesystem (SMB, NFS, SSHFS, WebDAV…).
#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn is_network_filesystem(fstype: &str) -> bool {
    NETWORK.contains(&fstype) || fstype.starts_with("nfs") || fstype.starts_with("cifs")
}

/// Which folders and drives are on other computers. It is asked for once, when a place is
/// opened, and after that answers by itself: a share that stopped answering holds up nobody.
#[derive(Clone, Debug, Default)]
pub struct Mounts(Vec<(PathBuf, bool)>);

impl Mounts {
    /// From the system's own list. No drive and no share is asked anything.
    pub fn now() -> Mounts {
        #[cfg(target_os = "macos")]
        return Mounts(crate::attributes::mounts());
        #[cfg(windows)]
        return Mounts((b'A'..=b'Z').filter(|l| windows_drive_is_remote(*l)).map(|l| (format!("{}:\\", l as char).into(), true)).collect());
        #[cfg(all(unix, not(target_os = "macos")))]
        return Mounts::in_table(&crate::files::read(Path::new("/proc/self/mounts"), 1 << 20).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default());
        #[cfg(not(any(unix, windows)))]
        Mounts::default()
    }

    /// Linux's mount table (`/proc/self/mounts`). Each line is `device mountpoint fstype options …`.
    /// Octal escapes in mountpoints (`\040` for a space) are decoded the way the kernel writes them.
    #[cfg(any(test, all(unix, not(target_os = "macos"))))]
    fn in_table(table: &str) -> Mounts {
        Mounts(table.lines().filter_map(|line| {
            let mut fields = line.split_whitespace();
            let (_device, mountpoint, fstype, _options) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
            Some((unescape(mountpoint).into(), is_network_filesystem(fstype)))
        }).collect())
    }

    /// The longest mountpoint above the path decides, so a local disk mounted inside a network
    /// folder is local. Of two at the same place, the later one is what is seen.
    pub fn is_remote(&self, path: &Path) -> bool {
        if cfg!(windows) { self.is_remote_on_windows(&path.to_string_lossy()) } else { self.is_mounted_remote(path) }
    }
    fn is_mounted_remote(&self, path: &Path) -> bool {
        self.0.iter().filter(|(at, _)| path.starts_with(at)).max_by_key(|(at, _)| at.as_os_str().len()).is_some_and(|m| m.1)
    }

    /// By the name alone, so it can be tested on any system.
    fn is_remote_on_windows(&self, name: &str) -> bool {
        match on_windows(name) {
            OnWindows::Share => true,
            OnWindows::Drive(letter) => self.0.iter().any(|(at, remote)| *remote && on_windows(&at.to_string_lossy()) == OnWindows::Drive(letter)),
            OnWindows::Other => false,
        }
    }
}

#[cfg(any(test, all(unix, not(target_os = "macos"))))]
/// The mount table writes a space (or a backslash) in a name as octal, such as `\040`.
fn unescape(name: &str) -> String {
    let (mut out, mut rest) = (vec![], name.as_bytes());
    while let Some((&byte, after)) = rest.split_first() {
        let code = after.get(..3).filter(|_| byte == b'\\').and_then(|digits| u8::from_str_radix(std::str::from_utf8(digits).ok()?, 8).ok());
        out.push(code.unwrap_or(byte));
        rest = if code.is_some() { &after[3..] } else { after };
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Debug, PartialEq)]
enum OnWindows { Share, Drive(u8), Other }

/// What a Windows path begins with: a share (`\\server\share`) or a drive. Full paths also come as
/// `\\?\C:\` and `\\?\UNC\server\share`, which only look like the names of shares.
fn on_windows(name: &str) -> OnWindows {
    let name = name.replace('/', "\\");
    let drive = |s: &str| match s.as_bytes() { [l, b':', ..] if l.is_ascii_alphabetic() => OnWindows::Drive(l.to_ascii_uppercase()), _ => OnWindows::Other };
    if let Some(rest) = name.strip_prefix(r"\\?\").or_else(|| name.strip_prefix(r"\\.\")) {
        return if rest.get(..4).is_some_and(|s| s.eq_ignore_ascii_case(r"UNC\")) { OnWindows::Share } else { drive(rest) };
    }
    match name.strip_prefix(r"\\") { Some(rest) if !rest.is_empty() => OnWindows::Share, Some(_) => OnWindows::Other, None => drive(&name) }
}

/// Whether `path` is on a network share: SMB/CIFS, NFS, SSHFS, WebDAV and the like.
pub fn is_remote(path: &Path) -> bool { Mounts::now().is_remote(path) }

#[cfg(windows)]
fn windows_drive_is_remote(letter: u8) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    let root = HSTRING::from(format!("{}:\\", letter as char));
    // SAFETY: a live, zero-ended string; 4 is DRIVE_REMOTE in Windows' drive types.
    unsafe { GetDriveTypeW(&root) == 4 }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
/dev/sda1 / ext4 rw,relatime 0 0
proc /proc proc rw 0 0
nas:/export/photos /mnt/nas nfs rw 0 0
//server/share /mnt/share cifs rw 0 0
/dev/sdb1 /mnt/nas/local ext4 rw 0 0
sshfs#me@host:/home /home/me/remote fuse.sshfs rw 0 0
server:/data /mnt/My\\040Share nfs4 rw 0 0
//server/pub /mnt/backup smb3 rw 0 0
odd line
";

    #[test]
    fn network_filesystems_are_known_by_name() {
        for yes in ["nfs", "nfs4", "cifs", "smb3", "afp", "sshfs", "fuse.sshfs", "9p", "davfs2", "fuse.rclone", "glusterfs", "ceph", "webdav"] {
            assert!(is_network_filesystem(yes), "{yes}");
        }
        for no in ["ext4", "btrfs", "xfs", "vfat", "exfat", "apfs", "tmpfs", "overlay", "proc", "fuse.gvfsd-fuse", ""] {
            assert!(!is_network_filesystem(no), "{no}");
        }
    }

    #[test]
    fn the_mount_table_decides_by_the_longest_matching_mount() {
        let all = Mounts::in_table(SAMPLE);
        let remote = |p: &str| all.is_mounted_remote(Path::new(p));
        assert!(remote("/mnt/nas/photos/a.jpg"));
        assert!(remote("/mnt/nas"));
        assert!(remote("/mnt/share/x"));
        assert!(remote("/home/me/remote/dir/b.png"));
        assert!(remote("/mnt/My Share/c.jpg"), "a space written as \\040 in the table");
        assert!(remote("/mnt/backup/z.jpg"));
        // A local disk mounted inside a network folder is local; a name that only starts like a mount is not under it.
        assert!(!remote("/mnt/nas/local/photo.jpg"));
        assert!(!remote("/mnt/nas2/photo.jpg"));
        assert!(!remote("/mnt/share2"));
        assert!(!remote("/home/photo.jpg"));
        assert!(!remote("/"));
        // No table, or only noise, means nothing is known to be remote.
        assert!(!Mounts::in_table("").is_mounted_remote(Path::new("/mnt/nas/a.jpg")));
        assert!(!Mounts::in_table("odd\n\n").is_mounted_remote(Path::new("/mnt/nas/a.jpg")));
    }

    #[test]
    fn windows_paths_say_whether_they_are_on_a_share() {
        let all = Mounts(vec![(r"Z:\".into(), true)]);
        for yes in [r"\\server\share\a.jpg", "//server/share/a.jpg", r"\\?\UNC\server\share\a.jpg", r"Z:\a.jpg", r"\\?\z:\photos\a.jpg"] { assert!(all.is_remote_on_windows(yes), "{yes}") }
        for no in [r"C:\Users\me\a.jpg", r"\\?\C:\Users\me\a.jpg", r"\\?\Volume{0}\a.jpg", "relative/a.jpg", r"\\", "//", "", "é"] { assert!(!all.is_remote_on_windows(no), "{no}") }
    }

    #[test]
    fn a_local_temporary_folder_is_not_remote() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_remote(dir.path()), "a temp folder should be on this computer");
        assert!(!is_remote(&dir.path().join("photo.jpg")));
    }
}
