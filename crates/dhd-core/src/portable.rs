//! Phones and cameras plugged in by USB, which show their files over MTP
//! or PTP rather than as a drive.
//!
//! DHD speaks neither. As with servers ([`crate::remote`]), the desktop
//! already knows how to show such a device as a folder: KDE's KIO through
//! kio-fuse, GNOME's GVfs under `$XDG_RUNTIME_DIR/gvfs`. This module finds
//! the devices that are plugged in, by reading what the kernel and udev
//! say about them, and asks one of the two for the folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::devices::Volume;
use crate::remote;

/// What a phone is listed as holding, where a drive has its filesystem.
pub const PHONE: &str = "mtp";
/// And a camera.
pub const CAMERA: &str = "ptp";

/// Whether a volume is one of these rather than a drive.
pub fn is_portable(volume: &Volume) -> bool {
    volume.filesystem == PHONE || volume.filesystem == CAMERA
}

fn read(file: PathBuf) -> Option<String> {
    let text = fs::read_to_string(file).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// What kind of device a USB device is, if it is one of ours.
///
/// udev has looked already: it marks what libmtp and gphoto2 know or have
/// probed. Before udev has got to a device just plugged in, its interfaces
/// say nearly as much: one of the still-image class is a camera, or a phone
/// set to share photos; one called "MTP" is a phone.
fn kind(device: &Path, udev: &Path) -> Option<&'static str> {
    let noted = read(device.join("dev"))
        .and_then(|number| read(udev.join(format!("c{number}"))))
        .unwrap_or_default();
    let marked = |key: &str| noted.lines().any(|line| line == format!("E:{key}=1"));
    if marked("ID_MTP_DEVICE") {
        return Some(PHONE);
    }
    if marked("ID_GPHOTO2") {
        return Some(CAMERA);
    }
    let name = device.file_name()?.to_string_lossy().into_owned();
    let mut found = None;
    for entry in fs::read_dir(device).ok()?.flatten() {
        let interface = entry.path();
        // Its interfaces are the folders named for it, with a colon.
        if !entry
            .file_name()
            .to_string_lossy()
            .starts_with(&format!("{name}:"))
        {
            continue;
        }
        if read(interface.join("interface")).as_deref() == Some("MTP") {
            return Some(PHONE);
        }
        if read(interface.join("bInterfaceClass")).as_deref() == Some("06") {
            found = Some(CAMERA);
        }
    }
    found
}

/// A name for a device from what it says of itself: "Google Pixel 7", and
/// not "SAMSUNG SAMSUNG_Android".
fn name(maker: Option<String>, product: Option<String>, kind: &str) -> String {
    let tidy = |text: String| text.replace('_', " ").trim().to_string();
    match (maker.map(tidy), product.map(tidy)) {
        (Some(maker), Some(product)) => {
            if product.to_lowercase().starts_with(&maker.to_lowercase()) {
                product
            } else {
                format!("{maker} {product}")
            }
        }
        (None, Some(only)) | (Some(only), None) => only,
        (None, None) if kind == CAMERA => "Camera".to_string(),
        (None, None) => "Phone".to_string(),
    }
}

/// The phones and cameras among the USB devices in `sys` (the kernel's
/// `/sys/bus/usb/devices`), with udev's notes on them in `udev`
/// (`/run/udev/data`). Each is a [`Volume`] that is not mounted, named by
/// its place on the bus: `/dev/bus/usb/001/012`.
pub fn list_from(sys: &Path, udev: &Path) -> Vec<Volume> {
    let mut found: Vec<Volume> = fs::read_dir(sys)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name_on_bus = entry.file_name().to_string_lossy().into_owned();
            // Not an interface (`1-4:1.0`), and not the bus's own hub.
            if name_on_bus.contains(':') || name_on_bus.starts_with("usb") {
                return None;
            }
            let device = entry.path();
            let kind = kind(&device, udev)?;
            let bus: u32 = read(device.join("busnum"))?.parse().ok()?;
            let number: u32 = read(device.join("devnum"))?.parse().ok()?;
            let node = PathBuf::from(format!("/dev/bus/usb/{bus:03}/{number:03}"));
            Some(Volume {
                device: node.clone(),
                drive: node,
                name: name(
                    read(device.join("manufacturer")),
                    read(device.join("product")),
                    kind,
                ),
                mount_point: None,
                removable: true,
                size: 0,
                filesystem: kind.to_string(),
            })
        })
        .collect();
    found.sort_by(|a, b| a.device.cmp(&b.device));
    found
}

/// The phones and cameras plugged in now. Reads small kernel files only:
/// nothing is asked of the devices.
pub fn list() -> Vec<Volume> {
    list_from(
        Path::new("/sys/bus/usb/devices"),
        Path::new("/run/udev/data"),
    )
}

/// The address GVfs has for the device at `node`, from what
/// `gio mount -li` lists: the `activation_root` of the volume whose
/// `unix-device` it is.
fn gvfs_address(listing: &str, node: &Path) -> Option<String> {
    let wanted = format!("unix-device: '{}'", node.display());
    let mut ours = false;
    for line in listing.lines() {
        let trimmed = line.trim();
        // A new volume, drive or mount begins at the margin.
        if !line.starts_with(' ') {
            ours = false;
        }
        if trimmed == wanted {
            ours = true;
        }
        if let (true, Some(address)) = (ours, trimmed.strip_prefix("activation_root=")) {
            return Some(address.to_string());
        }
    }
    None
}

/// The folder to show for what KDE has at the top of `mtp:/` or
/// `camera:/`: the device itself where there is one, the list of them
/// where there are several, and a refusal where there is none, which is a
/// phone that has not been unlocked.
fn device_folder(top: PathBuf) -> Result<PathBuf, String> {
    let mut inside: Vec<PathBuf> = fs::read_dir(&top)
        .map_err(|error| format!("{}: {error}", top.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    match inside.len() {
        0 => Err("it shows nothing yet".to_string()),
        1 => Ok(inside.remove(0)),
        _ => Ok(top),
    }
}

/// Asks the desktop to show a phone or camera as a folder, and returns the
/// folder. KDE is asked first, then GVfs, as for servers. The device has
/// to be unlocked and set to share its files, which is done on its own
/// screen; until then neither can show anything.
pub fn open(volume: &Volume) -> Result<PathBuf, String> {
    let camera = volume.filesystem == CAMERA;
    let kio = remote::kio_mount(if camera { "camera:/" } else { "mtp:/" })
        .and_then(device_folder)
        .and_then(|folder| match folder.is_dir() {
            true => Ok(folder),
            false => Err(format!("{} did not appear", folder.display())),
        });
    let kio = match kio {
        Ok(folder) => return Ok(folder),
        Err(error) => error,
    };
    let gvfs = remote::run("gio", &["mount", "-li"], Duration::from_secs(20))
        .and_then(|listed| {
            gvfs_address(&listed.stdout, &volume.device)
                .ok_or_else(|| "it is not among the devices GVfs lists".to_string())
        })
        .and_then(|address| remote::gio_mount(&address))
        .and_then(|folder| match folder.is_dir() {
            true => Ok(folder),
            false => Err(format!("{} did not appear", folder.display())),
        });
    gvfs.map_err(|gvfs| {
        format!(
            "Could not open {}: unlock it and choose file transfer on its screen, then try \
             again. KDE: {kio}. GVfs: {gvfs}",
            volume.name
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes a USB device as the kernel shows one.
    fn device(sys: &Path, on_bus: &str, files: &[(&str, &str)], interfaces: &[&[(&str, &str)]]) {
        let dir = sys.join(on_bus);
        fs::create_dir_all(&dir).unwrap();
        for (name, text) in files {
            fs::write(dir.join(name), format!("{text}\n")).unwrap();
        }
        for (index, interface) in interfaces.iter().enumerate() {
            let inside = dir.join(format!("{on_bus}:1.{index}"));
            fs::create_dir_all(&inside).unwrap();
            for (name, text) in *interface {
                fs::write(inside.join(name), format!("{text}\n")).unwrap();
            }
        }
    }

    #[test]
    fn phones_and_cameras_are_told_from_everything_else_plugged_in() {
        let dir = tempfile::tempdir().unwrap();
        let (sys, udev) = (dir.path().join("sys"), dir.path().join("udev"));
        fs::create_dir_all(&udev).unwrap();

        // A keyboard, a memory stick, and a hub of the machine's own.
        device(
            &sys,
            "5-1.3",
            &[
                ("busnum", "5"),
                ("devnum", "3"),
                ("dev", "189:514"),
                ("product", "Keyboard"),
            ],
            &[&[("bInterfaceClass", "03")]],
        );
        device(
            &sys,
            "2-1",
            &[
                ("busnum", "2"),
                ("devnum", "4"),
                ("dev", "189:131"),
                ("product", "Stick"),
            ],
            &[&[("bInterfaceClass", "08")]],
        );
        device(&sys, "usb1", &[("busnum", "1"), ("devnum", "1")], &[]);
        // A phone udev knows, whose interfaces say nothing useful.
        device(
            &sys,
            "1-4",
            &[
                ("busnum", "1"),
                ("devnum", "12"),
                ("dev", "189:11"),
                ("manufacturer", "SAMSUNG"),
                ("product", "SAMSUNG_Android"),
            ],
            &[&[("bInterfaceClass", "ff")]],
        );
        fs::write(
            udev.join("c189:11"),
            "E:ID_MODEL=x\nE:ID_MTP_DEVICE=1\nE:ID_GPHOTO2=1\n",
        )
        .unwrap();
        // One just plugged in, which udev has not got to: it says "MTP".
        device(
            &sys,
            "1-5",
            &[
                ("busnum", "1"),
                ("devnum", "13"),
                ("dev", "189:12"),
                ("manufacturer", "Google"),
                ("product", "Pixel 7"),
            ],
            &[&[("bInterfaceClass", "ff"), ("interface", "MTP")]],
        );
        // A camera, by its interface; and one with no name, by udev.
        device(
            &sys,
            "3-2",
            &[
                ("busnum", "3"),
                ("devnum", "7"),
                ("dev", "189:262"),
                ("product", "EOS 90D"),
            ],
            &[&[("bInterfaceClass", "06")]],
        );
        device(
            &sys,
            "3-3",
            &[("busnum", "3"), ("devnum", "8"), ("dev", "189:263")],
            &[],
        );
        fs::write(udev.join("c189:263"), "E:ID_GPHOTO2=1\n").unwrap();

        let found = list_from(&sys, &udev);
        let seen: Vec<(String, &str, &str)> = found
            .iter()
            .map(|volume| {
                (
                    volume.device.display().to_string(),
                    volume.name.as_str(),
                    volume.filesystem.as_str(),
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("/dev/bus/usb/001/012".to_string(), "SAMSUNG Android", "mtp"),
                ("/dev/bus/usb/001/013".to_string(), "Google Pixel 7", "mtp"),
                ("/dev/bus/usb/003/007".to_string(), "EOS 90D", "ptp"),
                ("/dev/bus/usb/003/008".to_string(), "Camera", "ptp"),
            ]
        );
        assert!(found.iter().all(is_portable));
        assert!(found.iter().all(|volume| volume.mount_point.is_none()));
        assert!(!found[0].ejectable(), "there is nothing to unmount");

        // No such folders at all: nothing, and no complaint.
        assert!(list_from(&dir.path().join("none"), &udev).is_empty());
    }

    #[test]
    fn the_address_gvfs_has_for_a_device_is_found_in_its_listing() {
        let listing = "\
Drive(0): Samsung SSD
  Type: GProxyDrive (GProxyVolumeMonitorUDisks2)
  ids:
   unix-device: '/dev/nvme0n1'
Volume(0): SAMSUNG Android
  Type: GProxyVolume (GProxyVolumeMonitorMTP)
  ids:
   unix-device: '/dev/bus/usb/001/012'
  activation_root=mtp://SAMSUNG_SAMSUNG_Android_R58M/
  themed icons:  [phone]
  can_mount=1
Volume(1): Canon Digital Camera
  Type: GProxyVolume (GProxyVolumeMonitorGPhoto2)
  ids:
   unix-device: '/dev/bus/usb/003/007'
  activation_root=gphoto2://Canon_Inc._Canon_Digital_Camera/
Volume(2): Data
  Type: GProxyVolume (GProxyVolumeMonitorUDisks2)
  ids:
   unix-device: '/dev/sda1'
";
        assert_eq!(
            gvfs_address(listing, Path::new("/dev/bus/usb/001/012")).as_deref(),
            Some("mtp://SAMSUNG_SAMSUNG_Android_R58M/")
        );
        assert_eq!(
            gvfs_address(listing, Path::new("/dev/bus/usb/003/007")).as_deref(),
            Some("gphoto2://Canon_Inc._Canon_Digital_Camera/")
        );
        // A drive has no such address, and nor has what is not listed.
        assert_eq!(gvfs_address(listing, Path::new("/dev/sda1")), None);
        assert_eq!(gvfs_address(listing, Path::new("/dev/nvme0n1")), None);
        assert_eq!(
            gvfs_address(listing, Path::new("/dev/bus/usb/009/009")),
            None
        );
        assert_eq!(gvfs_address("", Path::new("/dev/bus/usb/001/012")), None);
    }

    #[test]
    fn the_folder_shown_is_the_device_where_there_is_one() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().join("mtp");
        fs::create_dir(&top).unwrap();
        // Locked: KDE shows the top with nothing in it.
        assert_eq!(
            device_folder(top.clone()).unwrap_err(),
            "it shows nothing yet"
        );
        fs::create_dir(top.join("Pixel 7")).unwrap();
        assert_eq!(device_folder(top.clone()).unwrap(), top.join("Pixel 7"));
        fs::create_dir(top.join("Tablet")).unwrap();
        assert_eq!(device_folder(top.clone()).unwrap(), top);
        assert!(device_folder(dir.path().join("gone")).is_err());
    }

    #[test]
    fn this_machine_can_be_listed() {
        // Whatever is plugged in: only that it does not fall over.
        let _ = list();
    }
}
