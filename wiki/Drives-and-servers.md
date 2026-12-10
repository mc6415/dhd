# Drives and servers

USB sticks, other disks, phones, cameras and network shares: what DHD lists, how to open and eject them, and
what it needs from your system to do so. Keys are given as vim / conventional.

DHD does not mount anything itself. It asks the same services your desktop uses, so drives
land in the same places as with any other file manager, and the system's own password dialogs
come up when one is needed.

## Drives

### What is listed

The sidebar has a "Drives" section when there is anything to show in it. Removable drives come
first, then other filesystems. Each is named by its label; failing that, by the partition's label, then the drive's model,
then the device's name (`sdb1`).

| Listed | Not listed |
| --- | --- |
| USB sticks, memory cards, external disks | the running system's own filesystems: `/`, `/boot`, `/efi`, `/home`, `/usr`, `/var`, `/nix`, `/opt`, `/srv`, `/tmp` and anything under them |
| other partitions on your internal disks | swap |
| disks the system mounts at start-up somewhere else, such as `/mnt/storage` | firmware and recovery partitions (EFI, BIOS boot, reserved, recovery) |
| an encrypted partition, once it has been unlocked | an encrypted partition that is still locked |
| | loop devices (snaps, mounted images), LVM and RAID members |

A drive that is mounted is shown in full colour. One that is not is dimmed.

Plugging a drive in or taking it out is noticed within about a second.

### Opening one

Click it in the sidebar. Or press `g d` (`ctrl+shift+d`) for a list of drives and network
locations with their size, filesystem and where they are mounted; type to narrow it, `enter` to
go.

A drive that is not mounted is mounted first, then opened. It lands under
`/run/media/<you>/<label>`, as with other file managers. If your system wants a password to
mount it, the system asks.

### The menu

Right-click a drive in the sidebar:

| Drive | Menu |
| --- | --- |
| mounted | Open, Open in a new tab, Eject (or Unmount, for one that does not unplug), Properties |
| not mounted | Mount and open (a phone or a camera: Open) |

Eject is offered for the same drives that have the button beside them. A server's menu has
Open, Open in a new tab, Properties, and Disconnect where DHD can take the connection down.

### Ejecting

- Click the eject button beside the drive in the sidebar, or
- press `g e` (`ctrl+shift+u`) anywhere inside the drive.

Panes showing the drive leave it first, so that DHD is not what keeps it busy. If the drive
still will not let go, the status bar says why and the panes are put back where they were.

What happens depends on the drive:

| Drive | Eject does |
| --- | --- |
| Removable (USB stick, external disk) | unmounts every filesystem on it and powers it off. The status bar says it can be unplugged |
| Removable but cannot be powered off (a card in a reader, some enclosures) | unmounts it; it is safe to unplug |
| Not removable, mounted under `/run/media` or `/media` | unmounts it |
| Not removable, mounted by the system at start-up | nothing: it has no eject button, and `g e` says there is nothing here to eject |

Any pane that is showing the drive, in any tab, is sent to your home folder first, so nothing
is left looking at a folder that has gone.

A drive that is busy (a file on it is open somewhere) will not unmount; the status bar shows
the reason the system gives.

### What your system needs

| Program | From | For |
| --- | --- | --- |
| `lsblk` | util-linux | listing drives |
| `udisksctl` | udisks2, with its service running | mounting, unmounting, powering off |

Both are on nearly every desktop already. No root access is needed.

### Not there yet

- Locked encrypted drives (LUKS) cannot be unlocked from DHD. Unlock one elsewhere and it
  appears.
- There is no "unmount without powering off" for removable drives: Eject does both.

## Phones and cameras

A phone or a camera plugged in by USB does not show its files as a drive does: it hands them
over one at a time, over MTP (or PTP, for cameras and for phones set to share photos only).
DHD does not speak either. As with servers, it asks your desktop to show the device as a
folder, and browses the folder.

### What is listed

The phones and cameras plugged in are listed with the drives, in the sidebar under "Drives"
and in the drives picker (`g d` / `ctrl+shift+d`), with a phone for an icon. One appears a
moment after it is plugged in, and goes when it is unplugged.

A phone has to agree first. Until it is **unlocked** and set to **file transfer** (Android
asks what the USB connection is for; pull down its notification), there is nothing for anyone
to show. A camera has to be switched on, and some want to be put in a mode for the computer.

### Opening one

Click it, or pick it in the picker. The status bar says "Opening …" while the desktop is
asked, and then the window is in the device's folder: its storage, as folders. If the phone
is still locked, DHD says to unlock it and try again.

From there everything works as on a server: look, preview, copy off, copy on, delete, rename.
A few things are different, because of what MTP is:

- **It is slow**, and one thing at a time. A large folder of photos takes a while to list.
- **No folder sizes and no thumbnails in the grid**: both would mean reading every file off
  the phone. The preview pane still shows the picture under the cursor.
- **No trash.** `d` says so; `D` deletes for good.
- **Opening a file** opens it through the desktop's folder for the phone, which copies it off
  first. Large videos take a moment to start.

Once opened, the device stays where it was, under "Drives", no longer dimmed, and clicking it
goes straight to its folder. The folder the desktop made for it is not listed a second time
under "Network". If GVfs is showing it, the entry has a button to let go of it and its menu
has **Disconnect** (`g e` / `ctrl+shift+u` inside it does the same); one that KDE shows has
neither and closes by itself when unused. There is nothing to eject before unplugging, but let
a copy finish first.

Which folder is whose is known for a device opened from this window. For one that something
else opened (Dolphin, an earlier DHD), it is known when there is one phone and one phone's
folder. With two phones and no telling them apart, the folders are listed under "Network" as
before until you open each from here.

### What your system needs

One of the two, as for servers. KDE's is tried first:

| Desktop | Packages | How DHD asks |
| --- | --- | --- |
| KDE Plasma | `kio-extras` (for `mtp:/`; `kamera` for cameras) and `kio-fuse` | `busctl`, to have kio-fuse show `mtp:/` as a folder |
| Others | `gvfs-mtp` (and `gvfs-gphoto2` for cameras), with `gio` | `gio mount`, on the address `gio mount -li` gives for the device |

Finding the devices needs nothing: DHD reads what the kernel and udev say about what is
plugged in (`/sys/bus/usb/devices`, `/run/udev/data`).

### Not there yet

- **Opening a real phone was not tried when this was written.** Finding the devices, and
  reading what the two desktop tools answer, are tested against made-up devices; the asking
  itself is not. See [Troubleshooting](Troubleshooting.md#a-phone-shows-but-will-not-open).
- With two phones on KDE, opening either goes to a folder that holds both.
- Phones over Wi-Fi (KDE Connect and the like) are not listed.
- iPhones do not speak MTP. One set to share photos shows as a camera; its other files need
  `ifuse`, outside DHD, after which it is an ordinary folder.

## Servers

DHD speaks no network protocol itself. It asks your desktop to show a server as an ordinary
folder, and then browses that folder like any other.

### Connecting

Press `g c` (`ctrl+k`) and type an address at the "Connect to:" prompt:

```
sftp://me@example.org/srv/www
smb://nas/films
davs://cloud.example.org/remote.php/dav
```

An address is a kind, `://`, a host, and optionally a user before the host, a port after it,
and a folder. These kinds are accepted:

`sftp` `smb` `ftp` `ftps` `dav` `davs` `nfs` `afp` `fish`

An address that is not one of these, has no host, or has a space in it is refused at the
prompt, which stays open so you can put it right.

**Servers you have connected to are remembered.** At the prompt, `up` and `down` go through
them, the latest first, as a shell goes through what you typed before. They are also at the
foot of the list `g d` shows, marked "connect again". The last twenty are kept, in
`~/.local/state/dhd/servers`, one address a line; delete a line, or the file, to forget.

A password typed into an address (`sftp://me:secret@host`) is used for that connection and
**never kept or shown**: what is remembered, and what the status bar says, is
`sftp://me@host`.

DHD then tries two ways, in this order:

1. **KDE's kio-fuse.** This is tried first because KDE puts up its own password dialog when the
   server wants one.
2. **GNOME's GVfs** (`gio mount`). This works where no password has to be typed: with SSH keys
   or an agent, a password saved in the keyring, or a guest share.

When one of them succeeds DHD goes to the folder and says "Connected to …". When both fail, the
status bar gives both reasons. A connection is given two minutes, time to type a password
included.

Whether a kind works depends on what your desktop's KIO or GVfs has installed for it, not on
DHD.

### What is listed

The sidebar has a "Network" section listing what is reachable as a folder right now:

- locations mounted through GVfs, named like `example.org (sftp)`;
- locations kio-fuse is showing, named the same way;
- network filesystems the system has mounted itself, from `/etc/fstab` or by hand: `cifs`,
  `smb3`, `nfs`, `nfs4`, `ceph`, `9p`, `davfs`, `sshfs`, `rclone`. These are named by their
  source, such as `nas:/export`.

They are in the `g d` list as well. A location mounted by another program is noticed within a
few seconds.

### Disconnecting

Click the eject button beside the location, or press `g e` (`ctrl+shift+u`) inside it. Panes
showing it are sent to your home folder first, and come back if it would not disconnect.

Only GVfs locations can be disconnected from DHD:

| Mounted by | Eject |
| --- | --- |
| GVfs | disconnects it |
| kio-fuse | cannot be done from DHD. KDE closes it by itself when it is no longer used. There is no eject button, and `g e` says so |
| the system | cannot be done from DHD. Unmount it where it was mounted. There is no eject button, and `g e` says so |

### What your system needs

| Program | From | For |
| --- | --- | --- |
| `busctl` and kio-fuse | systemd; KDE | connecting through KDE |
| `gio` and GVfs | glib2; gvfs and its backends | connecting through GNOME, and disconnecting |

One of the two is enough. Without either, system mounts are still listed.

### Not there yet

- A remembered server cannot be forgotten from inside DHD: take its line out of
  `~/.local/state/dhd/servers`.
- A password typed into an address is handed to the program that connects on its command
  line, where other programs of yours could see it while it runs. Leave it out and be asked.
- There is no list of servers found on the network to browse.
- Connecting to a real server was not tried when this was written. Listing and the checking of
  addresses are tested; the two connecting commands are not.

## Working on drives and servers

Everything in [Files and folders](Files-and-folders.md) works on a drive or a server as it does
at home, with these differences:

- **The trash** is the desktop's, which keeps one on each drive. If something cannot be
  trashed where it is, the status bar says why; `D` deletes it for good.
- **Moving** between two drives is a copy followed by removing the original, so it takes as
  long as a copy.
- **Free space** for the drive you are on is at the right of the status bar.
- **A slow server** makes its folders slow to list. The rest of the window stays usable, and
  the "Network" section is refreshed one listing at a time so a server that has stopped
  answering does not pile up work.
