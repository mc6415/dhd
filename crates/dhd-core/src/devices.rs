//! Drives and the filesystems on them: listing them, mounting, unmounting
//! and powering off.
//!
//! The list comes from `lsblk`; mounting goes through UDisks2 by way of
//! `udisksctl`, the same service desktop file managers use, so no root
//! access is needed and mounts land under `/run/media/<user>/`.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde::Deserialize;
use serde_json::Value;

/// A filesystem that can be opened in the file manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    /// The device holding the filesystem, such as `/dev/sdb1`.
    pub device: PathBuf,
    /// The whole drive it is on, such as `/dev/sdb`.
    pub drive: PathBuf,
    /// Its label, or failing that the drive's model.
    pub name: String,
    /// Where it is mounted, if it is.
    pub mount_point: Option<PathBuf>,
    /// On a drive that can be unplugged.
    pub removable: bool,
    /// In bytes.
    pub size: u64,
    pub filesystem: String,
}

impl Volume {
    /// Whether unmounting it is an everyday thing to do: a drive that can be
    /// unplugged, or one mounted on request under `/run/media` or `/media`.
    /// A fixed drive mounted by the system at start-up is not.
    pub fn ejectable(&self) -> bool {
        self.mount_point.as_ref().is_some_and(|mount_point| {
            self.removable
                || mount_point.starts_with("/run/media")
                || mount_point.starts_with("/media")
        })
    }
}

#[derive(Deserialize)]
struct Listing {
    blockdevices: Vec<Block>,
}

/// One device as `lsblk --json` describes it. Older versions write flags
/// and sizes as text, so those are read leniently.
#[derive(Deserialize)]
struct Block {
    name: String,
    path: Option<String>,
    label: Option<String>,
    partlabel: Option<String>,
    fstype: Option<String>,
    #[serde(default)]
    size: Value,
    #[serde(default)]
    mountpoints: Vec<Option<String>>,
    /// What versions before `mountpoints` wrote.
    mountpoint: Option<String>,
    #[serde(default)]
    rm: Value,
    #[serde(default)]
    hotplug: Value,
    #[serde(rename = "type", default)]
    kind: String,
    model: Option<String>,
    parttypename: Option<String>,
    #[serde(default)]
    children: Vec<Block>,
}

fn flag(value: &Value) -> bool {
    match value {
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_u64() == Some(1),
        Value::String(text) => text == "1" || text == "true",
        _ => false,
    }
}

fn number(value: &Value) -> u64 {
    match value {
        Value::Number(number) => number.as_u64().unwrap_or(0),
        Value::String(text) => text.parse().unwrap_or(0),
        _ => 0,
    }
}

/// Filesystem types that are parts of something else, not places to open.
const NOT_FOR_OPENING: [&str; 6] = [
    "swap",
    "crypto_LUKS",
    "LVM2_member",
    "linux_raid_member",
    "zfs_member",
    "squashfs",
];

/// Mounts that belong to the running system. A filesystem mounted on one of
/// these is reached through the folder tree, not listed as a device.
fn is_system_mount(mount_point: &str) -> bool {
    const ROOTS: [&str; 9] = [
        "/boot", "/efi", "/home", "/usr", "/var", "/nix", "/opt", "/srv", "/tmp",
    ];
    mount_point == "/"
        || mount_point.starts_with('[')
        || ROOTS.iter().any(|root| {
            mount_point
                .strip_prefix(root)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
}

/// Partitions that exist for the firmware or the installer.
fn is_housekeeping(partition_type: &str) -> bool {
    let lower = partition_type.to_lowercase();
    ["efi system", "bios boot", "reserved", "recovery", "swap"]
        .iter()
        .any(|word| lower.contains(word))
}

/// What a walk down the device tree carries from a drive to its partitions.
#[derive(Clone, Default)]
struct Inherited {
    drive: Option<PathBuf>,
    model: Option<String>,
    removable: bool,
}

fn collect(block: &Block, parent: &Inherited, volumes: &mut Vec<Volume>) {
    let device = PathBuf::from(
        block
            .path
            .clone()
            .unwrap_or_else(|| format!("/dev/{}", block.name)),
    );
    let inherited = Inherited {
        drive: parent.drive.clone().or_else(|| Some(device.clone())),
        model: parent.model.clone().or_else(|| block.model.clone()),
        removable: parent.removable || flag(&block.rm) || flag(&block.hotplug),
    };
    for child in &block.children {
        collect(child, &inherited, volumes);
    }

    let Some(filesystem) = block.fstype.as_deref() else {
        return;
    };
    let mount_points: Vec<&str> = block
        .mountpoints
        .iter()
        .flatten()
        .map(String::as_str)
        .chain(block.mountpoint.as_deref())
        .collect();
    if NOT_FOR_OPENING.contains(&filesystem)
        || block.kind == "loop"
        || mount_points.iter().any(|point| is_system_mount(point))
        || block.parttypename.as_deref().is_some_and(is_housekeeping)
    {
        return;
    }

    let trimmed = |text: &Option<String>| {
        text.as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    let name = trimmed(&block.label)
        .or_else(|| trimmed(&block.partlabel))
        .or_else(|| trimmed(&inherited.model))
        .unwrap_or_else(|| block.name.clone());
    volumes.push(Volume {
        drive: inherited.drive.unwrap_or_else(|| device.clone()),
        device,
        name,
        mount_point: mount_points.first().map(PathBuf::from),
        removable: inherited.removable,
        size: number(&block.size),
        filesystem: filesystem.to_string(),
    });
}

/// Reads the output of `lsblk --json --bytes`. Removable drives come first.
pub fn parse(json: &str) -> Result<Vec<Volume>, String> {
    let listing: Listing = serde_json::from_str(json).map_err(|error| format!("lsblk: {error}"))?;
    let mut volumes = Vec::new();
    for block in &listing.blockdevices {
        collect(block, &Inherited::default(), &mut volumes);
    }
    volumes.sort_by_key(|volume| !volume.removable);
    Ok(volumes)
}

fn run(program: &str, arguments: &[&std::ffi::OsStr]) -> Result<String, String> {
    let output = Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => format!("{program} is not installed"),
            _ => format!("{program}: {error}"),
        })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(reason(program, &String::from_utf8_lossy(&output.stderr)))
}

/// The part of a tool's complaint worth showing: its first line, without
/// the D-Bus error name UDisks puts in front
/// (`Error mounting /dev/sdb1: GDBus.Error:org…NotAuthorized: Not authorized`).
fn reason(program: &str, complaint: &str) -> String {
    let line = complaint
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("failed");
    match line.split_once("GDBus.Error:") {
        Some((before, after)) => {
            let message = after.split_once(": ").map_or(after, |(_, message)| message);
            format!("{}{message}", before.trim_start_matches("Error "))
        }
        None => format!("{program}: {line}"),
    }
}

/// The filesystems worth showing, by asking `lsblk`.
pub fn list() -> Result<Vec<Volume>, String> {
    let columns =
        "NAME,PATH,LABEL,PARTLABEL,FSTYPE,SIZE,MOUNTPOINTS,RM,HOTPLUG,TYPE,MODEL,PARTTYPENAME";
    let json = run(
        "lsblk",
        &[
            "--json".as_ref(),
            "--bytes".as_ref(),
            "--output".as_ref(),
            columns.as_ref(),
        ],
    )?;
    parse(&json)
}

/// Where `udisksctl mount` says it mounted something:
/// `Mounted /dev/sdb1 at /run/media/me/STICK`.
fn mounted_at(output: &str) -> Option<PathBuf> {
    let (_, place) = output.lines().next()?.split_once(" at ")?;
    let place = place.trim();
    // Some versions end the sentence with a full stop.
    let place = if Path::new(place).is_dir() {
        place
    } else {
        place.trim_end_matches('.')
    };
    (!place.is_empty()).then(|| PathBuf::from(place))
}

/// Mounts a filesystem and returns where. If it is already mounted, that
/// place is returned.
pub fn mount(device: &Path) -> Result<PathBuf, String> {
    let already = || {
        list().ok().and_then(|volumes| {
            volumes
                .into_iter()
                .find(|volume| volume.device == device)
                .and_then(|volume| volume.mount_point)
        })
    };
    match run(
        "udisksctl",
        &["mount".as_ref(), "-b".as_ref(), device.as_os_str()],
    ) {
        Ok(output) => mounted_at(&output)
            .or_else(already)
            .ok_or_else(|| format!("{} was mounted, but not where", device.display())),
        Err(error) => already().ok_or(error),
    }
}

pub fn unmount(device: &Path) -> Result<(), String> {
    run(
        "udisksctl",
        &["unmount".as_ref(), "-b".as_ref(), device.as_os_str()],
    )
    .map(|_| ())
}

/// Unmounts everything on a volume's drive and powers the drive off, so it
/// can be unplugged. Returns whether the drive could be powered off; card
/// readers and some enclosures cannot, and are safe to unplug all the same.
pub fn eject(volume: &Volume) -> Result<bool, String> {
    let on_same_drive: Vec<Volume> = list()?
        .into_iter()
        .filter(|other| other.drive == volume.drive && other.mount_point.is_some())
        .collect();
    for other in &on_same_drive {
        unmount(&other.device)?;
    }
    let powered_off = run(
        "udisksctl",
        &[
            "power-off".as_ref(),
            "-b".as_ref(),
            volume.drive.as_os_str(),
        ],
    );
    Ok(powered_off.is_ok())
}

/// A number that changes when a drive is plugged in or taken out, or when
/// anything is mounted or unmounted. Cheap enough to ask for every second:
/// it reads two small kernel files and the names in a few folders, and no
/// devices.
pub fn fingerprint() -> u64 {
    let mut hasher = DefaultHasher::new();
    fs::read("/proc/self/mountinfo")
        .unwrap_or_default()
        .hash(&mut hasher);
    // Every disk and partition the kernel knows, with its size.
    fs::read("/proc/partitions")
        .unwrap_or_default()
        .hash(&mut hasher);
    // And every USB device by its number on its bus, which is a new one
    // each time a phone is plugged in or changes what it shares.
    for bus in fs::read_dir("/dev/bus/usb").into_iter().flatten().flatten() {
        let mut numbers: Vec<_> = fs::read_dir(bus.path())
            .into_iter()
            .flatten()
            .flatten()
            .map(|device| device.path())
            .collect();
        numbers.sort();
        numbers.hash(&mut hasher);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A desktop with two internal drives, a USB stick with two partitions,
    /// a card in a reader, an encrypted partition and a snap loop device.
    const MACHINE: &str = r#"{
      "blockdevices": [
        {"name":"zram0","path":"/dev/zram0","label":"zram0","fstype":"swap","size":67000000000,
         "mountpoints":["[SWAP]"],"rm":false,"hotplug":false,"type":"disk","model":null},
        {"name":"loop3","path":"/dev/loop3","fstype":"ext4","size":1000,
         "mountpoints":["/mnt/image"],"rm":false,"hotplug":false,"type":"loop"},
        {"name":"nvme1n1","path":"/dev/nvme1n1","fstype":null,"size":2000398934016,"mountpoints":[],
         "rm":false,"hotplug":false,"type":"disk","model":"WD Green SN3000 2TB",
         "children":[
           {"name":"nvme1n1p1","path":"/dev/nvme1n1p1","label":null,"partlabel":null,"fstype":"ext4",
            "size":2000397795328,"mountpoints":["/mnt/storage"],"rm":false,"hotplug":false,
            "type":"part","parttypename":"Linux filesystem"}]},
        {"name":"nvme0n1","path":"/dev/nvme0n1","fstype":null,"size":4000787030016,"mountpoints":[],
         "rm":false,"hotplug":false,"type":"disk","model":"CT4000T500SSD3",
         "children":[
           {"name":"nvme0n1p1","path":"/dev/nvme0n1p1","partlabel":"EFI system partition",
            "fstype":"vfat","size":8589934592,"mountpoints":["/boot"],"rm":false,"hotplug":false,
            "type":"part","parttypename":"EFI System"},
           {"name":"nvme0n1p2","path":"/dev/nvme0n1p2","fstype":"btrfs","size":3000000000000,
            "mountpoints":["/home","/var/log","/"],"rm":false,"hotplug":false,"type":"part",
            "parttypename":"Linux filesystem"},
           {"name":"nvme0n1p3","path":"/dev/nvme0n1p3","label":"Windows","fstype":"ntfs",
            "size":500000000000,"mountpoints":[null],"rm":false,"hotplug":false,"type":"part",
            "parttypename":"Microsoft basic data"},
           {"name":"nvme0n1p4","path":"/dev/nvme0n1p4","fstype":"ntfs","size":600000000,
            "mountpoints":[null],"rm":false,"hotplug":false,"type":"part",
            "parttypename":"Windows recovery environment"},
           {"name":"nvme0n1p5","path":"/dev/nvme0n1p5","fstype":"crypto_LUKS","size":900000000,
            "mountpoints":[null],"rm":false,"hotplug":false,"type":"part",
            "children":[
              {"name":"vault","path":"/dev/mapper/vault","label":"Vault","fstype":"ext4",
               "size":899000000,"mountpoints":[null],"rm":false,"hotplug":false,"type":"crypt"}]}]},
        {"name":"sda","path":"/dev/sda","fstype":null,"size":62000000000,"mountpoints":[],
         "rm":true,"hotplug":true,"type":"disk","model":"Cruzer Blade   ",
         "children":[
           {"name":"sda1","path":"/dev/sda1","label":"STICK","fstype":"exfat","size":61000000000,
            "mountpoints":["/run/media/me/STICK"],"rm":true,"hotplug":true,"type":"part"},
           {"name":"sda2","path":"/dev/sda2","label":" ","fstype":"ext4","size":1000000000,
            "mountpoints":[null],"rm":true,"hotplug":true,"type":"part"}]},
        {"name":"mmcblk0","path":"/dev/mmcblk0","label":"CAMERA","fstype":"vfat","size":"32000000000",
         "mountpoint":null,"rm":"0","hotplug":"1","type":"disk","model":null}
      ]}"#;

    #[test]
    fn the_listing_keeps_what_can_be_opened() {
        let volumes = parse(MACHINE).unwrap();
        let summary: Vec<(&str, &str, bool, Option<&str>)> = volumes
            .iter()
            .map(|volume| {
                (
                    volume.device.to_str().unwrap(),
                    volume.name.as_str(),
                    volume.removable,
                    volume.mount_point.as_deref().and_then(Path::to_str),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                ("/dev/sda1", "STICK", true, Some("/run/media/me/STICK")),
                ("/dev/sda2", "Cruzer Blade", true, None),
                ("/dev/mmcblk0", "CAMERA", true, None),
                (
                    "/dev/nvme1n1p1",
                    "WD Green SN3000 2TB",
                    false,
                    Some("/mnt/storage")
                ),
                ("/dev/nvme0n1p3", "Windows", false, None),
                ("/dev/mapper/vault", "Vault", false, None),
            ],
            "removable first; no swap, system, firmware, recovery, locked or loop devices"
        );

        let ejectable: Vec<bool> = volumes.iter().map(Volume::ejectable).collect();
        assert_eq!(
            ejectable,
            [true, false, false, false, false, false],
            "only what is mounted, and not the fixed drive mounted at start-up"
        );

        let stick = &volumes[0];
        assert_eq!(stick.drive, Path::new("/dev/sda"));
        assert_eq!(
            (stick.size, stick.filesystem.as_str()),
            (61000000000, "exfat")
        );
        let card = &volumes[2];
        assert_eq!(card.drive, card.device, "a filesystem on the bare drive");
        assert_eq!(card.size, 32000000000, "sizes written as text are read too");
    }

    #[test]
    fn system_mounts_are_told_from_others() {
        for system in ["/", "/boot", "/boot/efi", "/home", "/var/log", "[SWAP]"] {
            assert!(is_system_mount(system), "{system}");
        }
        for other in [
            "/mnt/storage",
            "/run/media/me/STICK",
            "/homework",
            "/bootleg",
        ] {
            assert!(!is_system_mount(other), "{other}");
        }
    }

    #[test]
    fn bad_output_is_an_error_not_a_crash() {
        assert!(parse("").unwrap_err().starts_with("lsblk: "));
        assert_eq!(parse(r#"{"blockdevices":[]}"#), Ok(Vec::new()));
        assert_eq!(
            parse(r#"{"blockdevices":[{"name":"sdz"}]}"#),
            Ok(Vec::new())
        );
    }

    #[test]
    fn udisks_messages_are_read() {
        assert_eq!(
            mounted_at("Mounted /dev/sdb1 at /run/media/me/My Stick\n"),
            Some(PathBuf::from("/run/media/me/My Stick"))
        );
        assert_eq!(
            mounted_at("Mounted /dev/sdb1 at /run/media/me/STICK.\n"),
            Some(PathBuf::from("/run/media/me/STICK"))
        );
        assert_eq!(mounted_at("something else"), None);

        assert_eq!(
            reason(
                "udisksctl",
                "Error mounting /dev/sdb1: GDBus.Error:org.freedesktop.UDisks2.Error.NotAuthorized: Not authorized to perform operation\n"
            ),
            "mounting /dev/sdb1: Not authorized to perform operation"
        );
        assert_eq!(
            reason("lsblk", "\nlsblk: bad column\nmore"),
            "lsblk: lsblk: bad column"
        );
        assert_eq!(reason("udisksctl", ""), "udisksctl: failed");
    }

    #[test]
    fn this_machine_can_be_listed() {
        // Only reads: nothing is mounted or changed.
        if Command::new("lsblk").arg("--version").output().is_err() {
            return;
        }
        let volumes = list().expect("lsblk output parses");
        assert!(volumes.iter().all(|volume| !volume.name.is_empty()));
        assert_eq!(fingerprint(), fingerprint());
    }
}
