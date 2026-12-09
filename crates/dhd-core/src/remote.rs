//! Network locations (SFTP, SMB and the like), by way of the mounts the
//! desktop already knows how to make.
//!
//! DHD speaks no network protocol itself. KDE's KIO and GNOME's GVfs can
//! both show a server as an ordinary folder; this module asks one of them to
//! do so and finds the folder. Mounts made any other way (`/etc/fstab`,
//! `sshfs`) are listed too.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Who made a mount, which decides how it is taken down again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// GVfs, under `$XDG_RUNTIME_DIR/gvfs`.
    Gvfs,
    /// KDE's kio-fuse.
    Kio,
    /// The system: `/etc/fstab`, `mount`, `sshfs`.
    System,
}

/// A network location that is reachable as a folder right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub path: PathBuf,
    pub via: Via,
}

impl Remote {
    /// What this is the folder of, when it is a phone or a camera and not
    /// a server: [`crate::portable::PHONE`] or [`crate::portable::CAMERA`].
    /// GVfs names the folder for how it speaks to the device; kio-fuse has
    /// a folder for each way of speaking, with the devices inside.
    pub fn portable(&self) -> Option<&'static str> {
        use crate::portable::{CAMERA, PHONE};
        let name = |path: &Path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        };
        match self.via {
            Via::Gvfs => {
                let folder = name(&self.path)?;
                if folder.starts_with("mtp:") {
                    Some(PHONE)
                } else if folder.starts_with("gphoto2:") {
                    Some(CAMERA)
                } else {
                    None
                }
            }
            Via::Kio => match name(self.path.parent()?)?.as_str() {
                "mtp" => Some(PHONE),
                "camera" => Some(CAMERA),
                _ => None,
            },
            Via::System => None,
        }
    }
}

/// Address kinds that can be connected to.
const SCHEMES: [&str; 9] = [
    "sftp", "smb", "ftp", "ftps", "dav", "davs", "nfs", "afp", "fish",
];

/// How long a connection may take, password typing included.
const CONNECT_LIMIT: Duration = Duration::from_secs(120);

/// Checks an address like `sftp://me@host/path` and tidies it.
pub fn check(address: &str) -> Result<String, String> {
    let address = address.trim();
    let example = "an address looks like sftp://host/folder or smb://server/share";
    let Some((scheme, rest)) = address.split_once("://") else {
        return Err(format!("Not an address: {example}"));
    };
    let scheme = scheme.to_lowercase();
    if !SCHEMES.contains(&scheme.as_str()) {
        return Err(format!(
            "Cannot connect with {scheme}://, only {}",
            SCHEMES.join(", ")
        ));
    }
    let host = rest.split('/').next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    if host.is_empty() || address.chars().any(char::is_whitespace) {
        return Err(format!("Not an address: {example}"));
    }
    Ok(format!("{scheme}://{rest}"))
}

/// The address without a password written into it (`user:secret@host`),
/// as it is safe to keep on disk and show again.
pub fn without_password(address: &str) -> String {
    let Some((scheme, rest)) = address.split_once("://") else {
        return address.to_string();
    };
    let (authority, path) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    // A colon after the last `@` is a port; before it, a password.
    let Some((user, host)) = authority.rsplit_once('@') else {
        return address.to_string();
    };
    let user = user.split(':').next().unwrap_or_default();
    format!("{scheme}://{user}@{host}{path}")
}

pub(crate) struct Finished {
    pub(crate) success: bool,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

/// Runs a program to its end with no input, or kills it at the time limit.
pub(crate) fn run(program: &str, arguments: &[&str], limit: Duration) -> Result<Finished, String> {
    let mut child = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => format!("{program} is not installed"),
            _ => format!("{program}: {error}"),
        })?;
    let drain = |stream: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut text = Vec::new();
            if let Some(stream) = stream {
                let _ = stream.take(1024 * 1024).read_to_end(&mut text);
            }
            String::from_utf8_lossy(&text).into_owned()
        })
    };
    let stdout = drain(
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    );
    let stderr = drain(
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    );

    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} took too long"));
            }
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(format!("{program}: {error}")),
        }
    };
    Ok(Finished {
        success: status.success(),
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("failed")
}

/// What `busctl` prints for a call that returns one string: `s "/a/b"`.
fn busctl_string(output: &str) -> Option<String> {
    let quoted = output.trim().strip_prefix("s \"")?.strip_suffix('"')?;
    Some(quoted.replace("\\\"", "\"").replace("\\\\", "\\"))
}

/// Asks KDE's kio-fuse for the folder that shows `address`. KDE puts up its
/// own password dialog when one is needed.
pub(crate) fn kio_mount(address: &str) -> Result<PathBuf, String> {
    let finished = run(
        "busctl",
        &[
            "--user",
            "--timeout=120",
            "call",
            "org.kde.KIOFuse",
            "/org/kde/KIOFuse",
            "org.kde.KIOFuse.VFS",
            "mountUrl",
            "s",
            address,
        ],
        CONNECT_LIMIT,
    )?;
    if !finished.success {
        let complaint = first_line(&finished.stderr);
        return Err(complaint.trim_start_matches("Call failed: ").to_string());
    }
    busctl_string(&finished.stdout)
        .map(PathBuf::from)
        .ok_or_else(|| "kio-fuse gave no folder".to_string())
}

/// The `local path:` line of `gio info`.
fn gio_local_path(output: &str) -> Option<PathBuf> {
    output
        .lines()
        .find_map(|line| line.trim().strip_prefix("local path: "))
        .map(PathBuf::from)
}

/// Asks GVfs to mount `address` and finds the folder. Works when no password
/// has to be typed: keys, an agent, a saved password or a guest share.
pub(crate) fn gio_mount(address: &str) -> Result<PathBuf, String> {
    let mounted = run("gio", &["mount", address], CONNECT_LIMIT)?;
    let info = run("gio", &["info", address], Duration::from_secs(20))?;
    match gio_local_path(&info.stdout) {
        Some(path) => Ok(path),
        // Being mounted already is fine; anything else is the reason.
        None if !mounted.success => Err(first_line(&mounted.stderr)
            .trim_start_matches("gio: ")
            .to_string()),
        None => Err("GVfs mounted it but shows no folder for it".to_string()),
    }
}

/// Connects to a server and returns the local folder that shows it. KDE's
/// kio-fuse is tried first because it can ask for a password; GVfs second.
pub fn connect(address: &str) -> Result<PathBuf, String> {
    let address = check(address)?;
    let kio = match kio_mount(&address) {
        Ok(path) if path.is_dir() => return Ok(path),
        Ok(path) => format!("{} did not appear", path.display()),
        Err(error) => error,
    };
    match gio_mount(&address) {
        Ok(path) if path.is_dir() => Ok(path),
        Ok(path) => Err(format!("{} did not appear", path.display())),
        Err(gio) => Err(format!("Could not connect. KDE: {kio}. GVfs: {gio}")),
    }
}

/// Takes a GVfs mount down. Others are left to whoever made them: kio-fuse
/// drops its own when idle, and system mounts need the system.
pub fn disconnect(remote: &Remote) -> Result<(), String> {
    match remote.via {
        Via::Gvfs => {
            let path = remote.path.to_string_lossy();
            let finished = run("gio", &["mount", "-u", &path], Duration::from_secs(30))?;
            if finished.success {
                Ok(())
            } else {
                Err(first_line(&finished.stderr)
                    .trim_start_matches("gio: ")
                    .to_string())
            }
        }
        Via::Kio => Err(format!(
            "{} is kept by KDE and closes by itself when unused",
            remote.name
        )),
        Via::System => Err(format!(
            "{} was mounted by the system; unmount it there",
            remote.name
        )),
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = bytes
            .get(index + 1..index + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[index], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                index += 3;
            }
            (byte, _) => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A readable name for a GVfs mount folder such as
/// `smb-share:server=nas,share=films` or `sftp:host=example.org,user=me`.
fn gvfs_name(folder: &str) -> String {
    let Some((scheme, details)) = folder.split_once(':') else {
        return folder.to_string();
    };
    let detail = |wanted: &str| {
        details
            .split(',')
            .filter_map(|pair| pair.split_once('='))
            .find(|(key, _)| *key == wanted)
            .map(|(_, value)| percent_decode(value))
    };
    let host = detail("host").or_else(|| detail("server"));
    let scheme = scheme.trim_end_matches("-share");
    match (host, detail("share"), detail("user")) {
        (Some(host), Some(share), _) => format!("{share} on {host} ({scheme})"),
        (Some(host), None, Some(user)) => format!("{user}@{host} ({scheme})"),
        (Some(host), None, None) => format!("{host} ({scheme})"),
        (None, ..) => folder.to_string(),
    }
}

/// Undoes the octal escapes the kernel uses for spaces and the like in the
/// mount table (`\040`).
fn unescape_mount(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let octal = bytes
            .get(index + 1..index + 4)
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 8).ok());
        match (bytes[index], octal) {
            (b'\\', Some(byte)) => {
                out.push(byte);
                index += 4;
            }
            (byte, _) => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Filesystem types that reach over the network.
const NETWORK_TYPES: [&str; 10] = [
    "cifs",
    "smb3",
    "nfs",
    "nfs4",
    "ceph",
    "9p",
    "davfs",
    "fuse.sshfs",
    "fuse.rclone",
    "fuse.davfs2",
];

/// (mount point, filesystem type, source) for each line of the kernel's
/// mount table.
fn mounts(table: &str) -> Vec<(PathBuf, String, String)> {
    table
        .lines()
        .filter_map(|line| {
            let (before, after) = line.split_once(" - ")?;
            let mount_point = before.split(' ').nth(4)?;
            let mut after = after.split(' ');
            let (kind, source) = (after.next()?, after.next()?);
            Some((
                PathBuf::from(unescape_mount(mount_point)),
                kind.to_string(),
                unescape_mount(source),
            ))
        })
        .collect()
}

fn folders_in(folder: &Path) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().into_owned(),
                entry.path(),
            )
        })
        .collect();
    found.sort();
    found
}

/// The network locations in a mount table, with what GVfs holds in
/// `gvfs_folder`.
fn list_from(table: &str, gvfs_folder: Option<&Path>) -> Vec<Remote> {
    let mut remotes = Vec::new();
    for (name, path) in gvfs_folder.map(folders_in).unwrap_or_default() {
        remotes.push(Remote {
            name: gvfs_name(&name),
            path,
            via: Via::Gvfs,
        });
    }
    for (mount_point, kind, source) in mounts(table) {
        if kind == "fuse.kio-fuse" {
            // kio-fuse shows each server as <scheme>/<server>.
            for (scheme, scheme_folder) in folders_in(&mount_point) {
                for (server, path) in folders_in(&scheme_folder) {
                    remotes.push(Remote {
                        name: format!("{server} ({scheme})"),
                        path,
                        via: Via::Kio,
                    });
                }
            }
        } else if NETWORK_TYPES.contains(&kind.as_str()) {
            remotes.push(Remote {
                name: source,
                path: mount_point,
                via: Via::System,
            });
        }
    }
    remotes
}

/// The network locations that are mounted now. Reads folders that a network
/// daemon answers for, so this can be slow: keep it off the UI thread.
pub fn list() -> Vec<Remote> {
    let table = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let gvfs = dirs::runtime_dir().map(|dir| dir.join("gvfs"));
    list_from(&table, gvfs.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_of_a_phone_is_told_from_a_server() {
        let at = |path: &str, via| Remote {
            name: String::new(),
            path: PathBuf::from(path),
            via,
        };
        let gvfs = "/run/user/1000/gvfs";
        let kio = "/run/user/1000/kio-fuse-AbCdEf";
        for (path, via, kind) in [
            (
                format!("{gvfs}/mtp:host=Google_Pixel_7_1A2B"),
                Via::Gvfs,
                Some("mtp"),
            ),
            (
                format!("{gvfs}/gphoto2:host=Canon_EOS_90D"),
                Via::Gvfs,
                Some("ptp"),
            ),
            (format!("{gvfs}/sftp:host=build,user=me"), Via::Gvfs, None),
            (
                format!("{gvfs}/smb-share:server=mtp,share=films"),
                Via::Gvfs,
                None,
            ),
            (format!("{kio}/mtp/Pixel 7"), Via::Kio, Some("mtp")),
            (format!("{kio}/camera/Canon EOS 90D"), Via::Kio, Some("ptp")),
            (format!("{kio}/sftp/build"), Via::Kio, None),
            (format!("{kio}/smb/mtp"), Via::Kio, None),
            ("/mnt/mtp/phone".to_string(), Via::System, None),
        ] {
            assert_eq!(at(&path, via).portable(), kind, "{path}");
        }
    }

    #[test]
    fn addresses_are_checked_before_anything_is_run() {
        assert_eq!(
            check(" SFTP://me@Host:22/srv "),
            Ok("sftp://me@Host:22/srv".into())
        );
        assert_eq!(check("smb://nas/films"), Ok("smb://nas/films".into()));
        for bad in [
            "",
            "nas",
            "/srv/files",
            "sftp://",
            "sftp:///path",
            "sftp://me@/x",
            "smb://my nas/x",
        ] {
            assert!(
                check(bad).unwrap_err().starts_with("Not an address"),
                "{bad}"
            );
        }
        let unknown = check("gopher://old/").unwrap_err();
        assert!(
            unknown.starts_with("Cannot connect with gopher://"),
            "{unknown}"
        );
        assert!(check("file:///etc").is_err());
        assert!(
            connect("not an address").is_err(),
            "nothing is run for a bad address"
        );
    }

    #[test]
    fn tool_output_is_read() {
        assert_eq!(
            busctl_string("s \"/run/user/1000/kio-fuse-AbC/sftp/me@host/srv\"\n"),
            Some("/run/user/1000/kio-fuse-AbC/sftp/me@host/srv".into())
        );
        assert_eq!(
            busctl_string(r#"s "/a \"b\" c""#),
            Some(r#"/a "b" c"#.into())
        );
        assert_eq!(busctl_string("b true"), None);

        let info = "display name: srv\nuri: sftp://host/srv\nlocal path: /run/user/1000/gvfs/sftp:host=host/srv\nattributes:\n";
        assert_eq!(
            gio_local_path(info),
            Some(PathBuf::from("/run/user/1000/gvfs/sftp:host=host/srv"))
        );
        assert_eq!(gio_local_path("uri: sftp://host/srv\n"), None);
        assert_eq!(
            first_line("\n  gio: no such host \nmore"),
            "gio: no such host"
        );
    }

    #[test]
    fn gvfs_folders_get_readable_names() {
        assert_eq!(
            gvfs_name("sftp:host=example.org,user=me"),
            "me@example.org (sftp)"
        );
        assert_eq!(gvfs_name("sftp:host=example.org"), "example.org (sftp)");
        assert_eq!(
            gvfs_name("smb-share:server=nas.local,share=my%20films"),
            "my films on nas.local (smb)"
        );
        assert_eq!(
            gvfs_name("dav:host=cloud,ssl=true,prefix=%2Fremote"),
            "cloud (dav)"
        );
        assert_eq!(gvfs_name("odd"), "odd");
        assert_eq!(gvfs_name("mtp:something=else"), "mtp:something=else");
    }

    #[test]
    fn network_mounts_are_found_in_the_mount_table() {
        let dir = tempfile::tempdir().unwrap();
        let gvfs = dir.path().join("gvfs");
        fs::create_dir_all(gvfs.join("sftp:host=example.org,user=me")).unwrap();
        fs::write(gvfs.join("stray-file"), "").unwrap();
        let kio = dir.path().join("kio-fuse-AbC");
        fs::create_dir_all(kio.join("sftp/me@build")).unwrap();
        fs::create_dir_all(kio.join("smb/nas")).unwrap();
        fs::write(kio.join("_control"), "").unwrap();

        let table = format!(
            "26 1 259:2 / / rw,relatime shared:1 - btrfs /dev/nvme0n1p2 rw,ssd\n\
             90 26 0:55 / /mnt/my\\040films rw,relatime shared:50 - cifs //nas/films rw,vers=3.0\n\
             91 26 0:56 / /mnt/build rw shared:51 - fuse.sshfs me@build:/srv rw,user_id=1000\n\
             92 26 0:57 / {} rw,nosuid shared:52 - fuse.kio-fuse kio-fuse rw,user_id=1000\n\
             93 26 0:58 / /run/user/1000/doc rw - fuse.portal portal rw\n\
             a broken line\n",
            kio.display()
        );
        let remotes = list_from(&table, Some(&gvfs));
        let summary: Vec<(&str, PathBuf, Via)> = remotes
            .iter()
            .map(|remote| (remote.name.as_str(), remote.path.clone(), remote.via))
            .collect();
        assert_eq!(
            summary,
            [
                (
                    "me@example.org (sftp)",
                    gvfs.join("sftp:host=example.org,user=me"),
                    Via::Gvfs
                ),
                ("//nas/films", PathBuf::from("/mnt/my films"), Via::System),
                ("me@build:/srv", PathBuf::from("/mnt/build"), Via::System),
                ("me@build (sftp)", kio.join("sftp/me@build"), Via::Kio),
                ("nas (smb)", kio.join("smb/nas"), Via::Kio),
            ]
        );
        assert!(list_from("", None).is_empty());

        // Only GVfs mounts are ours to take down.
        assert!(
            disconnect(&remotes[1])
                .unwrap_err()
                .contains("mounted by the system")
        );
        assert!(
            disconnect(&remotes[3])
                .unwrap_err()
                .contains("closes by itself")
        );
    }

    #[test]
    fn this_machine_can_be_listed() {
        // Only reads.
        let _ = list();
    }
}

#[cfg(test)]
mod password_tests {
    use super::without_password;

    #[test]
    fn a_password_is_not_kept_with_an_address() {
        for (written, kept) in [
            ("sftp://host/srv", "sftp://host/srv"),
            ("sftp://me@host/srv", "sftp://me@host/srv"),
            ("sftp://me:secret@host/srv", "sftp://me@host/srv"),
            (
                "smb://work;me:p@ss:word@nas:445/films/a:b",
                "smb://work;me@nas:445/films/a:b",
            ),
            ("ftp://host:2121", "ftp://host:2121"),
            ("ftp://me:x@[::1]:2121/pub", "ftp://me@[::1]:2121/pub"),
            ("not an address", "not an address"),
        ] {
            assert_eq!(without_password(written), kept);
        }
    }
}
