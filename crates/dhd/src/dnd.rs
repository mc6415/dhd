//! Dragging files out of the window and dropping them into it.
//!
//! The window toolkit does neither on Wayland, so this speaks to the
//! compositor itself: on the window's own connection, the way the clipboard
//! library does, with a queue and a thread of its own. Files travel as a
//! `text/uri-list`, which is what file managers, browsers and chat programs
//! all take and give.
//!
//! What is here that can be tested without a compositor (the lists of
//! addresses) is; the rest can only be tried in a real window.

use std::collections::HashMap;
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use wayland_client::backend::{Backend, ObjectId, WaylandError};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_data_source::{self, WlDataSource};
use wayland_client::protocol::wl_pointer::{self, WlPointer};
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_seat::{self, WlSeat};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, event_created_child};

/// How files are named when they are dragged: an address a line.
const URI_LIST: &str = "text/uri-list";
/// The same as plain paths, for what takes text and not files (a terminal,
/// an editor).
const PLAIN: [&str; 2] = ["text/plain;charset=utf-8", "text/plain"];
/// The most that is read of what is dropped. A list of files is small;
/// anything bigger is not one.
const MOST: u64 = 8 * 1024 * 1024;

/// What the window is told.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Files that would be taken are being dragged over the window, and
    /// are at this place in it now. `own` says they are the ones being
    /// dragged out of it.
    Over { x: f64, y: f64, own: bool },
    /// They have gone again without being dropped.
    Left,
    /// Files were dropped on the window, at this place in it. `own` says
    /// they are the ones that were being dragged out of it.
    Dropped {
        paths: Vec<PathBuf>,
        x: f64,
        y: f64,
        own: bool,
    },
}

enum Request {
    /// Start dragging these, from the press that is under way. `within`
    /// says they may be dropped back on the window, somewhere else in it.
    Drag { paths: Vec<PathBuf>, within: bool },
    /// What was dropped has been read: tell its source so.
    Finish(WlDataOffer),
    /// The window is going: stop, while its connection is still there.
    Stop,
}

/// The way to ask the thread for something: the request, then a byte down
/// a pipe to wake it.
struct Asker {
    requests: mpsc::Sender<Request>,
    wake: PipeWriter,
}

impl Asker {
    fn ask(&self, request: Request) {
        if self.requests.send(request).is_ok() {
            let _ = (&self.wake).write_all(&[1]);
        }
    }

    fn another(&self) -> Option<Self> {
        Some(Self {
            requests: self.requests.clone(),
            wake: self.wake.try_clone().ok()?,
        })
    }
}

/// Drag and drop for one window. Dropping it stops the thread, which has
/// to happen before the window's connection to the compositor goes.
pub struct Dnd {
    asker: Asker,
    /// Hears from the thread when it has stopped.
    stopped: mpsc::Receiver<()>,
}

impl Drop for Dnd {
    fn drop(&mut self) {
        self.asker.ask(Request::Stop);
        // Not for ever: quitting must not hang on it.
        let _ = self
            .stopped
            .recv_timeout(std::time::Duration::from_millis(300));
    }
}

impl std::fmt::Debug for Dnd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Dnd")
    }
}

impl Dnd {
    /// Starts it for the window with this Wayland display and surface.
    /// `tell` is called, from another thread, when something is dropped.
    /// Nothing is said if it cannot start: the window works without.
    ///
    /// # Safety
    ///
    /// `display` must be the window's live `wl_display` and `surface` its
    /// `wl_surface`, and both must stay so for as long as the program runs.
    pub unsafe fn start(
        display: usize,
        surface: usize,
        tell: impl Fn(Event) + Send + Sync + 'static,
    ) -> Option<Self> {
        if display == 0 || surface == 0 {
            return None;
        }
        // SAFETY: the caller's promise about `display`.
        let backend = unsafe { Backend::from_foreign_display((display as *mut ()).cast()) };
        let conn = Connection::from_backend(backend);
        // SAFETY: the caller's promise about `surface`.
        let id = unsafe { ObjectId::from_ptr(WlSurface::interface(), (surface as *mut ()).cast()) }
            .ok()?;
        let surface = WlSurface::from_id(&conn, id).ok()?;

        let (requests, asked) = mpsc::channel();
        let (woken, wake) = std::io::pipe().ok()?;
        let asker = Asker { requests, wake };
        let for_thread = asker.another()?;
        let (stopping, stopped) = mpsc::channel();
        std::thread::Builder::new()
            .name("dhd-dnd".to_string())
            .spawn(move || {
                // It ends when the window goes or the compositor does;
                // either way there is no one left to tell.
                let _ = run(conn, surface, asked, woken, for_thread, Arc::new(tell));
                let _ = stopping.send(());
            })
            .ok()?;
        Some(Self { asker, stopped })
    }

    /// Starts dragging these files, from the mouse press that is under way.
    /// Without one, nothing happens. `within` says whether the window has
    /// somewhere else of its own to drop them, another pane; without one a
    /// drop back on the window would only be where they came from.
    pub fn drag(&self, paths: Vec<PathBuf>, within: bool) {
        if !paths.is_empty() {
            self.asker.ask(Request::Drag { paths, within });
        }
    }
}

/// What is known of something on offer.
#[derive(Default)]
struct Offered {
    /// The kinds of thing it can be had as.
    kinds: Vec<String>,
    /// What the compositor has settled on being done with it.
    action: Option<DndAction>,
}

/// A drag that is over the window now.
struct Over {
    offer: WlDataOffer,
    /// It is files that would be taken.
    wanted: bool,
    /// It is what is being dragged out of this window.
    own: bool,
    x: f64,
    y: f64,
    /// Where it was when the window was last told.
    told: (f64, f64),
}

/// How far a drag moves over the window before the window is told again.
const TELL_AFTER: f64 = 4.0;

struct State {
    conn: Connection,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    surface: WlSurface,
    pointer: Option<WlPointer>,
    /// The serial of the mouse press that is under way, which a drag has
    /// to name to be let start.
    press: Option<u32>,
    offered: HashMap<ObjectId, Offered>,
    over: Option<Over>,
    /// What is being dragged out of the window, while it is.
    dragging: Option<(WlDataSource, Arc<Vec<PathBuf>>, bool)>,
    asker: Asker,
    tell: Arc<dyn Fn(Event) + Send + Sync>,
}

fn run(
    conn: Connection,
    surface: WlSurface,
    asked: mpsc::Receiver<Request>,
    woken: PipeReader,
    asker: Asker,
    tell: Arc<dyn Fn(Event) + Send + Sync>,
) -> Result<(), Box<dyn std::error::Error>> {
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let handle = queue.handle();
    let seat: WlSeat = globals.bind(&handle, 1..=5, ())?;
    // Version 3 is the first with the say in what a drop does.
    let manager: WlDataDeviceManager = globals.bind(&handle, 3..=3, ())?;
    let device = manager.get_data_device(&seat, &handle, ());
    let mut state = State {
        conn,
        manager,
        device,
        surface,
        pointer: None,
        press: None,
        offered: HashMap::new(),
        over: None,
        dragging: None,
        asker,
        tell,
    };

    loop {
        while let Ok(request) = asked.try_recv() {
            if matches!(request, Request::Stop) {
                state.drag_ended();
                let _ = queue.flush();
                return Ok(());
            }
            state.act(request, &handle);
        }
        queue.dispatch_pending(&mut state)?;
        match queue.flush() {
            Ok(()) => {}
            Err(WaylandError::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(error) => return Err(error.into()),
        }
        // The window's own thread reads the same connection. Each says it
        // is about to read, waits, and reads only if there is something;
        // the library sees to it that both get their events.
        let Some(reading) = queue.prepare_read() else {
            continue;
        };
        let mut waiting = [
            libc::pollfd {
                fd: reading.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: woken.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: `waiting` is two valid entries, and lives past the call.
        let ready = unsafe { libc::poll(waiting.as_mut_ptr(), 2, -1) };
        if ready < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error.into());
        }
        if waiting[1].revents != 0 {
            let mut bytes = [0u8; 64];
            // Nothing left to read means the window has gone.
            if matches!((&woken).read(&mut bytes), Ok(0) | Err(_)) {
                return Ok(());
            }
        }
        if waiting[0].revents & libc::POLLIN != 0 {
            match reading.read() {
                Ok(_) => {}
                Err(WaylandError::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(error) => return Err(error.into()),
            }
        } else if waiting[0].revents != 0 {
            // The compositor has gone.
            return Ok(());
        }
    }
}

impl State {
    fn act(&mut self, request: Request, handle: &QueueHandle<Self>) {
        match request {
            Request::Drag { paths, within } => {
                let (Some(serial), None) = (self.press, &self.dragging) else {
                    return;
                };
                let source = self.manager.create_data_source(handle, ());
                source.offer(URI_LIST.to_string());
                for kind in PLAIN {
                    source.offer(kind.to_string());
                }
                // What takes them says which: a copy, or a move it makes
                // itself.
                source.set_actions(DndAction::Copy | DndAction::Move);
                self.device
                    .start_drag(Some(&source), &self.surface, None, serial);
                self.dragging = Some((source, Arc::new(paths), within));
            }
            Request::Finish(offer) => {
                // Only a drop that was settled as a copy or a move may be
                // called finished; anything else is just let go.
                let settled = self
                    .offered
                    .get(&offer.id())
                    .and_then(|offered| offered.action)
                    .is_some_and(|action| {
                        action.contains(DndAction::Copy) || action.contains(DndAction::Move)
                    });
                if settled {
                    offer.finish();
                }
                self.forget(&offer);
            }
            // Seen to before it gets here.
            Request::Stop => {}
        }
    }

    /// Lets go of something that was on offer.
    fn forget(&mut self, offer: &WlDataOffer) {
        self.offered.remove(&offer.id());
        offer.destroy();
    }

    /// The drag out of the window is over, however it ended.
    fn drag_ended(&mut self) {
        if let Some((source, _, _)) = self.dragging.take() {
            source.destroy();
        }
    }

    /// Reads what was dropped, away from this thread, and passes it on.
    fn take(&mut self, over: Over) {
        let Ok((mut reader, writer)) = std::io::pipe() else {
            self.forget(&over.offer);
            return;
        };
        over.offer.receive(URI_LIST.to_string(), writer.as_fd());
        let _ = self.conn.flush();
        // The source has its own end now; with this one closed, reading
        // ends when the source is done.
        drop(writer);
        let (tell, asker) = (self.tell.clone(), self.asker.another());
        let (offer, x, y) = (over.offer, over.x, over.y);
        // If the thread cannot start the offer goes with it, and the
        // compositor lets go of it when the next drag comes.
        let _ = std::thread::Builder::new()
            .name("dhd-drop".to_string())
            .spawn(move || {
                let mut text = Vec::new();
                let _ = (&mut reader).take(MOST).read_to_end(&mut text);
                let paths = paths_from_uri_list(&text);
                if !paths.is_empty() {
                    tell(Event::Dropped {
                        paths,
                        x,
                        y,
                        own: false,
                    });
                }
                if let Some(asker) = asker {
                    asker.ask(Request::Finish(offer));
                }
            });
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        (): &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
            && capabilities.contains(wl_seat::Capability::Pointer)
            && state.pointer.is_none()
        {
            state.pointer = Some(seat.get_pointer(handle, ()));
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Button {
            serial,
            state: pressed,
            ..
        } = event
        {
            // While something is dragged the mouse is the compositor's, and
            // no press is heard: one that is means the drag never began.
            state.drag_ended();
            state.press =
                matches!(pressed, WEnum::Value(wl_pointer::ButtonState::Pressed)).then_some(serial);
        }
    }
}

impl Dispatch<WlDataDeviceManager, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlDataDeviceManager,
        _: <WlDataDeviceManager as Proxy>::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::DataOffer { id } => {
                state.offered.insert(id.id(), Offered::default());
            }
            wl_data_device::Event::Enter {
                serial, x, y, id, ..
            } => {
                let Some(offer) = id else { return };
                // Files from somewhere else; or the ones being dragged out
                // of here, when the window has another pane to take them.
                let own = state.dragging.is_some();
                let wanted = match &state.dragging {
                    Some((_, _, within)) => *within,
                    None => state
                        .offered
                        .get(&offer.id())
                        .is_some_and(|offered| offered.kinds.iter().any(|kind| kind == URI_LIST)),
                };
                if wanted {
                    offer.accept(serial, Some(URI_LIST.to_string()));
                    offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Copy);
                    (state.tell)(Event::Over { x, y, own });
                } else {
                    offer.accept(serial, None);
                }
                if let Some(before) = state.over.replace(Over {
                    offer,
                    wanted,
                    own,
                    x,
                    y,
                    told: (x, y),
                }) {
                    state.forget(&before.offer);
                }
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                if let Some(over) = &mut state.over {
                    (over.x, over.y) = (x, y);
                    let moved = (x - over.told.0).abs() + (y - over.told.1).abs();
                    if over.wanted && moved >= TELL_AFTER {
                        over.told = (x, y);
                        (state.tell)(Event::Over {
                            x,
                            y,
                            own: over.own,
                        });
                    }
                }
            }
            wl_data_device::Event::Leave => {
                if let Some(over) = state.over.take() {
                    if over.wanted {
                        (state.tell)(Event::Left);
                    }
                    state.forget(&over.offer);
                }
            }
            wl_data_device::Event::Drop => {
                let Some(over) = state.over.take() else {
                    return;
                };
                // The window's own files need no fetching: it knows which
                // they are, and does what is to be done with them itself.
                // Letting the offer go unfinished ends the drag.
                if let (true, true, Some((_, paths, _))) = (over.own, over.wanted, &state.dragging)
                {
                    (state.tell)(Event::Dropped {
                        paths: paths.to_vec(),
                        x: over.x,
                        y: over.y,
                        own: true,
                    });
                    state.forget(&over.offer);
                    return;
                }
                let settled = state
                    .offered
                    .get(&over.offer.id())
                    .and_then(|offered| offered.action)
                    .is_some_and(|action| !action.is_empty());
                if over.wanted && settled && !over.own {
                    state.take(over);
                } else {
                    if over.wanted {
                        (state.tell)(Event::Left);
                    }
                    state.forget(&over.offer);
                }
            }
            // What is copied to the clipboard is offered here too. It is
            // the clipboard library's business; this lets go of its copy.
            wl_data_device::Event::Selection { id: Some(offer) } => state.forget(&offer),
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<WlDataOffer, ()> for State {
    fn event(
        state: &mut Self,
        offer: &WlDataOffer,
        event: wl_data_offer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(offered) = state.offered.get_mut(&offer.id()) else {
            return;
        };
        match event {
            wl_data_offer::Event::Offer { mime_type } => offered.kinds.push(mime_type),
            wl_data_offer::Event::Action {
                dnd_action: WEnum::Value(action),
            } => offered.action = Some(action),
            _ => {}
        }
    }
}

impl Dispatch<WlDataSource, ()> for State {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let ours = state
            .dragging
            .as_ref()
            .filter(|(dragged, _, _)| dragged == source)
            .map(|(_, paths, _)| paths.clone());
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let Some(paths) = ours else { return };
                // Written away from this thread: what reads may be slow.
                let _ = std::thread::Builder::new()
                    .name("dhd-drag".to_string())
                    .spawn(move || send(&paths, &mime_type, fd));
            }
            wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished => {
                if ours.is_some() {
                    state.drag_ended();
                } else {
                    source.destroy();
                }
            }
            _ => {}
        }
    }
}

/// Writes the dragged files to whoever asked, as the kind asked for.
fn send(paths: &[PathBuf], kind: &str, to: OwnedFd) {
    let text = if kind == URI_LIST {
        uri_list(paths).into_bytes()
    } else {
        let mut lines = Vec::new();
        for (index, path) in paths.iter().enumerate() {
            if index > 0 {
                lines.push(b'\n');
            }
            lines.extend_from_slice(path.as_os_str().as_bytes());
        }
        lines
    };
    let _ = std::fs::File::from(to).write_all(&text);
}

/// Files as a list of addresses, a line each: `file:///home/me/a%20b.txt`.
pub fn uri_list(paths: &[PathBuf]) -> String {
    let mut list = String::new();
    for path in paths {
        list.push_str("file://");
        for &byte in path.as_os_str().as_bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                    list.push(byte as char);
                }
                other => list.push_str(&format!("%{other:02X}")),
            }
        }
        list.push_str("\r\n");
    }
    list
}

/// The files in a list of addresses. Anything that is not a file on this
/// machine (a web link, a file on another host) is left out.
pub fn paths_from_uri_list(list: &[u8]) -> Vec<PathBuf> {
    list.split(|&byte| byte == b'\n' || byte == b'\r')
        .filter(|line| !line.is_empty() && !line.starts_with(b"#"))
        .filter_map(|line| {
            let rest = line.strip_prefix(b"file://")?;
            // An address may name the machine: only this one will do.
            let rest = rest.strip_prefix(b"localhost").unwrap_or(rest);
            if !rest.starts_with(b"/") {
                return None;
            }
            let mut bytes = Vec::with_capacity(rest.len());
            let mut at = 0;
            while at < rest.len() {
                let hex = |byte: u8| (byte as char).to_digit(16);
                match (rest[at], rest.get(at + 1), rest.get(at + 2)) {
                    (b'%', Some(&high), Some(&low))
                        if hex(high).is_some() && hex(low).is_some() =>
                    {
                        bytes.push((hex(high)? * 16 + hex(low)?) as u8);
                        at += 3;
                    }
                    (byte, _, _) => {
                        bytes.push(byte);
                        at += 1;
                    }
                }
            }
            Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
        })
        // The whole filesystem is not something to drop.
        .filter(|path: &PathBuf| path != Path::new("/"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_go_out_and_come_in_as_a_list_of_addresses() {
        let paths = vec![
            PathBuf::from("/home/me/plain.txt"),
            PathBuf::from("/home/me/with space & 100%.txt"),
            PathBuf::from("/home/me/späti/日本.txt"),
        ];
        let list = uri_list(&paths);
        assert!(list.starts_with("file:///home/me/plain.txt\r\n"));
        assert!(list.contains("file:///home/me/with%20space%20%26%20100%25.txt\r\n"));
        assert!(list.is_ascii());
        // And back, whatever is in the names.
        assert_eq!(paths_from_uri_list(list.as_bytes()), paths);

        // What other programs send: comments, a machine's name, plain line
        // ends, and things that are not files here.
        let sent = b"# from somewhere\nfile:///tmp/a.txt\nfile://localhost/tmp/b%20c.txt\r\n\
                     https://example.org/page\nfile://elsewhere/tmp/d.txt\nnot an address\n\
                     file:///tmp/odd%zz.txt\n";
        assert_eq!(
            paths_from_uri_list(sent),
            [
                PathBuf::from("/tmp/a.txt"),
                PathBuf::from("/tmp/b c.txt"),
                PathBuf::from("/tmp/odd%zz.txt"),
            ]
        );
        assert!(paths_from_uri_list(b"").is_empty());
    }
}
