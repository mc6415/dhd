//! What DHD is doing, shown by the desktop while DHD's own window is out
//! of sight: `dhd-portal --progress`.
//!
//! DHD starts this beside itself and writes a line a second for each
//! operation that is running, and one when it ends. They are shown the way
//! the desktop shows such things:
//!
//! - on Plasma, as a job in its notifications, with a bar, the speed and a
//!   button to stop it: what Dolphin's copies look like. This is asked of
//!   `org.kde.JobViewServer`, which keeps a job only for as long as whoever
//!   asked stays on the bus, so it cannot be done with a command a time.
//! - elsewhere, as an ordinary notification that is replaced as the
//!   operation goes on, with the `value` hint that mako, dunst and others
//!   draw as a bar, and a "Stop" action.
//!
//! When the desktop's stop button is pressed, a line goes back to DHD,
//! which does the stopping. This program never touches a file.
//!
//! ```text
//! DHD writes (fields parted by tabs)                 and reads
//! job  7  54  2254857830  4187593113  88080384       dhd-progress 1  plasma
//!      3  12  26000  Copying  3 of 12 · …  /mnt/b    stop  7
//! end  7  done  Copying finished  Copied 12 items
//! ```
//!
//! A `job` line is: the operation's number; how far along it is in
//! hundredths, or `-` if that cannot be told; bytes written, and to write
//! in all (0 for not known); bytes a second; items done, and in all;
//! milliseconds it has run; what it is doing in a word; a line saying how
//! it is going, for desktops that are not given the figures; and the folder
//! things are going to, if there is one. An `end` line is: the number;
//! `done`, `failed` or `stopped`; a heading; and what came of it.

use std::collections::HashMap;
use std::future::poll_fn;
use std::path::Path;
use std::time::Duration;

use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt};
use zbus::export::futures_core::Stream;
use zbus::message::Flags;
use zbus::{Connection, Message, MessageStream, OwnedObjectPath, Variant};

/// The first thing written back: which program this is, and how the
/// lines are understood. Then the name of what shows the operations.
pub const GREETING: &str = "dhd-progress 1";

/// Which application the operations belong to: the name of DHD's desktop
/// file, from which the desktop takes its name and icon.
const DESKTOP_ENTRY: &str = "dhd";

const TRACKER: &str = "org.kde.JobViewServer";
const TRACKER_PATH: &str = "/JobViewServer";
const VIEW: &str = "org.kde.JobViewV3";
const NOTIFIER: &str = "org.freedesktop.Notifications";
const NOTIFIER_PATH: &str = "/org/freedesktop/Notifications";

/// `KJob::Killable`: the job can be stopped, so a button for it is shown.
const KILLABLE: i32 = 1;
/// The error Plasma reads as "stopped by the user", and says nothing of.
const STOPPED: u32 = 1;
/// The first error that is an application's own (`KJob::UserDefinedError`).
const FAILED: u32 = 100;

/// How long the desktop is given to answer.
const PATIENCE: Duration = Duration::from_secs(5);

/// What shows the operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shower {
    /// Plasma's job tracker.
    Plasma,
    /// Whatever shows notifications.
    Notifications,
}

impl Shower {
    /// Plasma's job tracker where it is running, and notifications
    /// everywhere else.
    pub async fn find(connection: &Connection) -> Self {
        let tracked = connection
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "NameHasOwner",
                &(TRACKER,),
            )
            .await
            .ok()
            .and_then(|reply| reply.body().deserialize::<bool>().ok());
        if tracked == Some(true) {
            Self::Plasma
        } else {
            Self::Notifications
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Plasma => "plasma",
            Self::Notifications => "notifications",
        }
    }

    /// The signals that say a stop button was pressed, or a notification
    /// put away.
    fn signals(self) -> &'static str {
        match self {
            Self::Plasma => "type='signal',interface='org.kde.JobViewV3',member='cancelRequested'",
            Self::Notifications => "type='signal',interface='org.freedesktop.Notifications'",
        }
    }
}

/// How one operation is going.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub id: u64,
    /// How far along, in hundredths, where that can be told.
    pub percent: Option<u32>,
    pub bytes_done: u64,
    /// 0 for not known.
    pub bytes_total: u64,
    /// Bytes a second.
    pub speed: u64,
    pub items_done: u64,
    pub items_total: u64,
    pub elapsed_ms: u64,
    /// What it is doing, as in "Copying".
    pub title: String,
    /// How it is going, in a line.
    pub info: String,
    /// The folder things are going to, or nothing.
    pub dest: String,
}

/// How an operation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Done,
    Failed,
    Stopped,
}

/// A line from DHD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    Job(State),
    End {
        id: u64,
        how: How,
        heading: String,
        message: String,
    },
}

/// Reads a line from DHD. One that is not understood is nothing.
pub fn parse(line: &str) -> Option<Line> {
    let mut fields = line.split('\t');
    let number = |fields: &mut std::str::Split<'_, char>| fields.next()?.parse::<u64>().ok();
    match fields.next()? {
        "job" => {
            let id = number(&mut fields)?;
            let percent = match fields.next()? {
                "-" => None,
                percent => Some(percent.parse::<u32>().ok()?.min(100)),
            };
            Some(Line::Job(State {
                id,
                percent,
                bytes_done: number(&mut fields)?,
                bytes_total: number(&mut fields)?,
                speed: number(&mut fields)?,
                items_done: number(&mut fields)?,
                items_total: number(&mut fields)?,
                elapsed_ms: number(&mut fields)?,
                title: fields.next()?.to_string(),
                info: fields.next()?.to_string(),
                dest: fields.next().unwrap_or_default().to_string(),
            }))
        }
        "end" => Some(Line::End {
            id: number(&mut fields)?,
            how: match fields.next()? {
                "done" => How::Done,
                "failed" => How::Failed,
                "stopped" => How::Stopped,
                _ => return None,
            },
            heading: fields.next()?.to_string(),
            message: fields.next().unwrap_or_default().to_string(),
        }),
        _ => None,
    }
}

/// What Plasma's job view is told of an operation: the figures, from which
/// it words the rest itself.
fn job_properties(state: &State) -> HashMap<&'static str, Variant<'_>> {
    let mut properties: HashMap<&'static str, Variant<'_>> = HashMap::new();
    properties.insert("title", state.title.as_str().into());
    if let Some(percent) = state.percent {
        properties.insert("percent", Variant::U32(percent));
    }
    properties.insert("processedBytes", Variant::U64(state.bytes_done));
    if state.bytes_total > 0 {
        properties.insert("totalBytes", Variant::U64(state.bytes_total));
    }
    properties.insert("speed", Variant::U64(state.speed));
    properties.insert("processedItems", Variant::U64(state.items_done));
    properties.insert("totalItems", Variant::U64(state.items_total));
    properties.insert(
        "elapsedTime",
        Variant::I64(i64::try_from(state.elapsed_ms).unwrap_or(i64::MAX)),
    );
    if !state.dest.is_empty() {
        properties.insert("destUrl", crate::ask::uri(Path::new(&state.dest)).into());
    }
    properties
}

/// Text as a notification's second line takes it: most of what shows
/// notifications reads markup there.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The operations on show, and the connection they are shown through.
pub struct Desk {
    connection: Connection,
    shower: Shower,
    /// Whom to address: nobody in particular when the connection is to
    /// one program and not to a bus.
    named: bool,
    /// Plasma's view of each operation.
    views: HashMap<u64, OwnedObjectPath>,
    /// The notification for each operation.
    notes: HashMap<u64, u32>,
    /// Operations whose notification was put away: they are not shown
    /// again until they end.
    put_away: Vec<u64>,
}

impl Desk {
    pub fn new(connection: Connection, shower: Shower) -> Self {
        let named = connection.is_bus();
        Self {
            connection,
            shower,
            named,
            views: HashMap::new(),
            notes: HashMap::new(),
            put_away: Vec::new(),
        }
    }

    fn to(&self, name: &'static str) -> Option<&'static str> {
        self.named.then_some(name)
    }

    /// Says something to a job view without waiting for an answer: there
    /// is none worth having, and a desktop that has stopped answering
    /// must not hold everything else up.
    async fn say<B>(&self, view: &OwnedObjectPath, member: &str, body: &B)
    where
        B: zbus::export::serde::Serialize + zbus::DynamicType,
    {
        let mut message = Message::method_call(view.as_str(), member)
            .interface(VIEW)
            .with_flags(Flags::NO_REPLY_EXPECTED);
        if let Some(name) = self.to(TRACKER) {
            message = message.destination(name);
        }
        if let Ok(message) = message.build(body) {
            let _ = self.connection.send(&message).await;
        }
    }

    /// Shows an operation, or brings what is shown of it up to date.
    pub async fn show(&mut self, state: &State) {
        match self.shower {
            Shower::Plasma => self.show_job(state).await,
            Shower::Notifications => {
                if !self.put_away.contains(&state.id) {
                    let replaces = self.notes.get(&state.id).copied().unwrap_or(0);
                    let hints = note_hints(state.percent);
                    let actions = ["stop", "Stop"];
                    if let Some(note) = self
                        .notify(replaces, &state.title, &state.info, &actions, hints, 0)
                        .await
                    {
                        self.notes.insert(state.id, note);
                    }
                }
            }
        }
    }

    async fn show_job(&mut self, state: &State) {
        let properties = job_properties(state);
        if let Some(view) = self.views.get(&state.id) {
            self.say(view, "update", &(properties,)).await;
            return;
        }
        let mut hints = properties;
        // It has run for a while already: there is no call to wait and
        // see whether it is worth showing.
        hints.insert("immediate", Variant::Bool(true));
        let request = (DESKTOP_ENTRY, KILLABLE, hints);
        let asked = self.connection.call_method(
            self.to(TRACKER),
            TRACKER_PATH,
            Some("org.kde.JobViewServerV2"),
            "requestView",
            &request,
        );
        let view = tokio::time::timeout(PATIENCE, asked)
            .await
            .ok()
            .and_then(Result::ok)
            .and_then(|reply| reply.body().deserialize::<OwnedObjectPath>().ok());
        if let Some(view) = view {
            self.views.insert(state.id, view);
        }
    }

    /// Sends a notification and gives the number it was given.
    async fn notify(
        &self,
        replaces: u32,
        heading: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<&'static str, Variant<'_>>,
        stays_ms: i32,
    ) -> Option<u32> {
        let note = (
            "DHD",
            replaces,
            DESKTOP_ENTRY,
            heading,
            escaped(body),
            actions,
            hints,
            stays_ms,
        );
        let sent = self.connection.call_method(
            self.to(NOTIFIER),
            NOTIFIER_PATH,
            Some(NOTIFIER),
            "Notify",
            &note,
        );
        tokio::time::timeout(PATIENCE, sent)
            .await
            .ok()
            .and_then(Result::ok)
            .and_then(|reply| reply.body().deserialize::<u32>().ok())
    }

    /// Says how an operation ended, and stops showing it as running.
    pub async fn end(&mut self, id: u64, how: How, heading: &str, message: &str) {
        match self.shower {
            Shower::Plasma => {
                let Some(view) = self.views.remove(&id) else {
                    return;
                };
                let none: HashMap<&str, Variant<'_>> = HashMap::new();
                match how {
                    How::Done => {
                        // What came of it, in place of the count.
                        let mut last: HashMap<&str, Variant<'_>> = HashMap::new();
                        last.insert("infoMessage", message.into());
                        last.insert("percent", Variant::U32(100));
                        self.say(&view, "update", &(last,)).await;
                        self.say(&view, "terminate", &(0u32, "", none)).await;
                    }
                    How::Failed => self.say(&view, "terminate", &(FAILED, message, none)).await,
                    How::Stopped => self.say(&view, "terminate", &(STOPPED, "", none)).await,
                }
            }
            Shower::Notifications => {
                let note = self.notes.remove(&id).unwrap_or(0);
                self.put_away.retain(|put_away| *put_away != id);
                if how == How::Stopped {
                    if note != 0 {
                        let _ = self
                            .connection
                            .call_method(
                                self.to(NOTIFIER),
                                NOTIFIER_PATH,
                                Some(NOTIFIER),
                                "CloseNotification",
                                &(note,),
                            )
                            .await;
                    }
                    return;
                }
                // In place of the one with the bar, and for the usual time.
                self.notify(note, heading, message, &[], note_hints(None), -1)
                    .await;
            }
        }
    }

    /// The operation a signal from the desktop asks to have stopped, if
    /// that is what it is. A notification put away is noted here too.
    pub fn asked_to_stop(&mut self, signal: &Message) -> Option<u64> {
        let header = signal.header();
        let member = header.member()?.as_str().to_string();
        match self.shower {
            Shower::Plasma => {
                let path = header.path()?;
                (member == "cancelRequested")
                    .then(|| {
                        self.views
                            .iter()
                            .find(|(_, view)| view.as_str() == path.as_str())
                    })
                    .flatten()
                    .map(|(id, _)| *id)
            }
            Shower::Notifications => {
                let of = |note: u32| {
                    self.notes
                        .iter()
                        .find(|(_, shown)| **shown == note)
                        .map(|(id, _)| *id)
                };
                match member.as_str() {
                    "ActionInvoked" => {
                        let (note, action): (u32, String) = signal.body().deserialize().ok()?;
                        of(note).filter(|_| action == "stop")
                    }
                    "NotificationClosed" => {
                        let (note, _why): (u32, u32) = signal.body().deserialize().ok()?;
                        if let Some(id) = of(note) {
                            self.notes.remove(&id);
                            self.put_away.push(id);
                        }
                        None
                    }
                    _ => None,
                }
            }
        }
    }

    /// DHD has gone: nothing is left on show as if it were still running.
    pub async fn leave(&mut self) {
        let ids: Vec<u64> = self
            .views
            .keys()
            .chain(self.notes.keys())
            .copied()
            .collect();
        for id in ids {
            self.end(id, How::Stopped, "", "").await;
        }
    }
}

/// What a notification says of itself beside its words.
fn note_hints(percent: Option<u32>) -> HashMap<&'static str, Variant<'static>> {
    let mut hints: HashMap<&'static str, Variant<'static>> = HashMap::new();
    hints.insert("desktop-entry", DESKTOP_ENTRY.into());
    if let Some(percent) = percent {
        // Drawn as a bar by what draws such things.
        hints.insert("value", Variant::I32(percent.min(100) as i32));
    }
    hints
}

/// Shows what DHD says on `input` until that closes, and writes back on
/// `output` what the desktop asks to have stopped.
pub async fn run(
    connection: Connection,
    shower: Shower,
    input: impl AsyncBufRead + Unpin,
    mut output: impl AsyncWrite + Unpin,
) -> zbus::Result<()> {
    let mut signals = MessageStream::for_match_rule(shower.signals(), &connection, None).await?;
    let greeting = format!("{GREETING}\t{}\n", shower.name());
    if output.write_all(greeting.as_bytes()).await.is_err() || output.flush().await.is_err() {
        return Ok(());
    }

    let mut desk = Desk::new(connection, shower);
    let mut lines = input.lines();
    loop {
        tokio::select! {
            line = lines.next_line() => match line {
                Ok(Some(line)) => match parse(&line) {
                    Some(Line::Job(state)) => desk.show(&state).await,
                    Some(Line::End { id, how, heading, message }) => {
                        desk.end(id, how, &heading, &message).await;
                    }
                    None => {}
                },
                // DHD has closed its end, or gone.
                _ => break,
            },
            signal = poll_fn(|context| std::pin::Pin::new(&mut signals).poll_next(context)) => match signal {
                Some(Ok(signal)) => {
                    if let Some(id) = desk.asked_to_stop(&signal) {
                        let line = format!("stop\t{id}\n");
                        if output.write_all(line.as_bytes()).await.is_err()
                            || output.flush().await.is_err()
                        {
                            break;
                        }
                    }
                }
                Some(Err(_)) => {}
                // The desktop's end has closed.
                None => break,
            },
        }
    }
    desk.leave().await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;
    use std::sync::{Arc, Mutex};

    use tokio::io::BufReader;
    use zbus::{Guid, ObjectServer, OwnedVariant, connection::Builder, interface};

    use super::*;

    const JOB: &str = "job\t7\t54\t2254857830\t4187593113\t88080384\t3\t12\t26000\tCopying\t\
                       3 of 12 · 2.1 of 3.9 GiB\t/mnt/back up";

    #[test]
    fn lines_are_read_as_they_are_written() {
        let Some(Line::Job(state)) = parse(JOB) else {
            panic!("not read as a job");
        };
        assert_eq!(state.id, 7);
        assert_eq!(state.percent, Some(54));
        assert_eq!(
            (state.bytes_done, state.bytes_total),
            (2254857830, 4187593113)
        );
        assert_eq!(state.speed, 88080384);
        assert_eq!((state.items_done, state.items_total), (3, 12));
        assert_eq!(state.elapsed_ms, 26000);
        assert_eq!(state.title, "Copying");
        assert_eq!(state.info, "3 of 12 · 2.1 of 3.9 GiB");
        assert_eq!(state.dest, "/mnt/back up");

        // How far along is not always known, and not everything goes
        // somewhere.
        let Some(Line::Job(state)) = parse("job\t2\t-\t0\t0\t0\t0\t1\t900\tDeleting\tDeleting")
        else {
            panic!("not read as a job");
        };
        assert_eq!(state.percent, None);
        assert_eq!(state.dest, "");

        assert_eq!(
            parse("end\t7\tfailed\tCopying finished with problems\tCould not copy a.txt"),
            Some(Line::End {
                id: 7,
                how: How::Failed,
                heading: "Copying finished with problems".to_string(),
                message: "Could not copy a.txt".to_string(),
            })
        );

        for nonsense in [
            "",
            "job",
            "job\tseven",
            "end\t7\tsomehow\tx\ty",
            "stop\t7",
            JOB.trim_start_matches("job\t"),
        ] {
            assert_eq!(parse(nonsense), None, "{nonsense:?}");
        }
    }

    #[test]
    fn plasma_is_given_the_figures() {
        let Some(Line::Job(state)) = parse(JOB) else {
            panic!("not read as a job");
        };
        let properties = job_properties(&state);
        assert_eq!(properties["title"], Variant::from("Copying"));
        assert_eq!(properties["percent"], Variant::U32(54));
        assert_eq!(properties["totalBytes"], Variant::U64(4187593113));
        assert_eq!(properties["processedItems"], Variant::U64(3));
        assert_eq!(
            properties["destUrl"],
            Variant::from("file:///mnt/back%20up")
        );
        // Plasma words the rest from these: no line of DHD's is in its way.
        assert!(!properties.contains_key("infoMessage"));
    }

    /// What a stand-in for the desktop was asked, in order.
    type Asked = Arc<Mutex<Vec<String>>>;

    fn words(properties: &HashMap<String, OwnedVariant>, keys: &[&str]) -> String {
        keys.iter()
            .filter_map(|key| {
                let value = properties.get(*key)?;
                let value = match &**value {
                    Variant::Str(text) => text.to_string(),
                    Variant::U32(number) => number.to_string(),
                    Variant::U64(number) => number.to_string(),
                    Variant::I32(number) => number.to_string(),
                    Variant::Bool(flag) => flag.to_string(),
                    other => format!("{other:?}"),
                };
                Some(format!("{key}={value}"))
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Plasma's job tracker, as far as it is used here.
    struct Tracker(Asked);

    #[interface(name = "org.kde.JobViewServerV2")]
    impl Tracker {
        #[zbus(name = "requestView")]
        async fn request_view(
            &self,
            desktop_entry: &str,
            capabilities: i32,
            hints: HashMap<String, OwnedVariant>,
            #[zbus(object_server)] server: &ObjectServer,
        ) -> OwnedObjectPath {
            let path = "/org/kde/notificationmanager/jobs/JobView_1";
            self.0.lock().unwrap().push(format!(
                "view for {desktop_entry} ({capabilities}): {}",
                words(&hints, &["title", "percent", "totalItems", "immediate"])
            ));
            server.at(path, JobView(self.0.clone())).await.unwrap();
            OwnedObjectPath::try_from(path).unwrap()
        }
    }

    struct JobView(Asked);

    #[interface(name = "org.kde.JobViewV3")]
    impl JobView {
        #[zbus(name = "update")]
        fn update(&self, properties: HashMap<String, OwnedVariant>) {
            self.0.lock().unwrap().push(format!(
                "update: {}",
                words(&properties, &["percent", "processedItems", "infoMessage"])
            ));
        }

        #[zbus(name = "terminate")]
        fn terminate(&self, code: u32, message: &str, _hints: HashMap<String, OwnedVariant>) {
            self.0
                .lock()
                .unwrap()
                .push(format!("terminate: {code} {message:?}"));
        }
    }

    /// Whatever shows notifications, as far as it is used here.
    struct Notifier(Asked);

    #[interface(name = "org.freedesktop.Notifications")]
    impl Notifier {
        #[allow(clippy::too_many_arguments)]
        fn notify(
            &self,
            app: &str,
            replaces: u32,
            icon: &str,
            heading: &str,
            body: &str,
            actions: Vec<String>,
            hints: HashMap<String, OwnedVariant>,
            stays: i32,
        ) -> u32 {
            self.0.lock().unwrap().push(format!(
                "notify {app}/{icon} replacing {replaces}: {heading} | {body} | {} | {} | {stays}",
                actions.join(","),
                words(&hints, &["desktop-entry", "value"])
            ));
            41
        }

        fn close_notification(&self, note: u32) {
            self.0.lock().unwrap().push(format!("close {note}"));
        }
    }

    /// The program at work between a pipe that stands for DHD and a
    /// stand-in for the desktop, over a socket pair of the test's own:
    /// never the session bus.
    struct Rig {
        asked: Asked,
        desktop: Connection,
        to_program: tokio::io::DuplexStream,
        from_program: BufReader<tokio::io::DuplexStream>,
        program: tokio::task::JoinHandle<()>,
    }

    impl Rig {
        async fn new(shower: Shower) -> Self {
            let asked: Asked = Arc::default();
            let (ours, theirs) = UnixStream::pair().unwrap();
            let desktop = Builder::unix_stream(ours).server(Guid::generate()).p2p();
            let desktop = match shower {
                Shower::Plasma => desktop.serve_at(TRACKER_PATH, Tracker(asked.clone())),
                Shower::Notifications => desktop.serve_at(NOTIFIER_PATH, Notifier(asked.clone())),
            };
            let client = Builder::unix_stream(theirs).p2p();
            let (desktop, client) = tokio::try_join!(desktop.build(), client.build()).unwrap();

            let (to_program, input) = tokio::io::duplex(4096);
            let (output, from_program) = tokio::io::duplex(4096);
            let program = tokio::spawn(async move {
                run(client, shower, BufReader::new(input), output)
                    .await
                    .unwrap();
            });
            Self {
                asked,
                desktop,
                to_program,
                from_program: BufReader::new(from_program),
                program,
            }
        }

        async fn write(&mut self, line: &str) {
            self.to_program.write_all(line.as_bytes()).await.unwrap();
            self.to_program.write_all(b"\n").await.unwrap();
        }

        async fn read(&mut self) -> String {
            let mut line = String::new();
            tokio::time::timeout(PATIENCE, self.from_program.read_line(&mut line))
                .await
                .expect("nothing was written back")
                .unwrap();
            line.trim_end().to_string()
        }

        /// What the desktop has been asked, once that is `count` things.
        async fn asked(&self, count: usize) -> Vec<String> {
            for _ in 0..300 {
                let asked = self.asked.lock().unwrap().clone();
                if asked.len() >= count {
                    return asked;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!(
                "the desktop was asked only {:?}",
                self.asked.lock().unwrap()
            );
        }
    }

    #[tokio::test]
    async fn plasma_shows_a_job_and_can_stop_it() {
        let mut rig = Rig::new(Shower::Plasma).await;
        assert_eq!(rig.read().await, "dhd-progress 1\tplasma");

        rig.write(JOB).await;
        rig.write(
            &JOB.replace("\t54\t", "\t61\t")
                .replace("\t3\t12\t", "\t4\t12\t"),
        )
        .await;
        assert_eq!(
            rig.asked(2).await,
            [
                "view for dhd (1): title=Copying percent=54 totalItems=12 immediate=true",
                "update: percent=61 processedItems=4",
            ]
        );

        // The stop button in the desktop's popup: DHD is told, and does it.
        rig.desktop
            .emit_signal(
                None::<&str>,
                "/org/kde/notificationmanager/jobs/JobView_1",
                VIEW,
                "cancelRequested",
                &(),
            )
            .await
            .unwrap();
        assert_eq!(rig.read().await, "stop\t7");

        rig.write("end\t7\tstopped\tCopying stopped\tStopped").await;
        assert_eq!(rig.asked(3).await[2], "terminate: 1 \"\"");

        // One that ends well says what came of it; one that does not,
        // what went wrong.
        rig.write(&JOB.replace("job\t7", "job\t8")).await;
        rig.write("end\t8\tdone\tCopying finished\tCopied 12 items")
            .await;
        let asked = rig.asked(6).await;
        assert_eq!(
            asked[4..],
            [
                "update: percent=100 infoMessage=Copied 12 items",
                "terminate: 0 \"\"",
            ]
        );
        rig.write(&JOB.replace("job\t7", "job\t9")).await;
        rig.write("end\t9\tfailed\tCopying finished with problems\tNo room left")
            .await;
        assert_eq!(rig.asked(8).await[7], "terminate: 100 \"No room left\"");

        // DHD goes while something is on show: it is not left there.
        rig.write(&JOB.replace("job\t7", "job\t10")).await;
        rig.asked(9).await;
        rig.to_program.shutdown().await.unwrap();
        (&mut rig.program).await.unwrap();
        assert_eq!(rig.asked(10).await[9], "terminate: 1 \"\"");
    }

    #[tokio::test]
    async fn elsewhere_a_notification_is_kept_up_to_date() {
        let mut rig = Rig::new(Shower::Notifications).await;
        assert_eq!(rig.read().await, "dhd-progress 1\tnotifications");

        rig.write(&JOB.replace("3 of 12", "3 of 12 <&>")).await;
        rig.write(&JOB.replace("\t54\t", "\t61\t")).await;
        assert_eq!(
            rig.asked(2).await,
            [
                "notify DHD/dhd replacing 0: Copying | 3 of 12 &lt;&amp;&gt; · 2.1 of 3.9 GiB | \
                 stop,Stop | desktop-entry=dhd value=54 | 0",
                "notify DHD/dhd replacing 41: Copying | 3 of 12 · 2.1 of 3.9 GiB | stop,Stop | \
                 desktop-entry=dhd value=61 | 0",
            ]
        );

        // Its "Stop" action; any other, or another notification's, is not
        // DHD's business.
        let signal = async |member: &str, body: (u32, &str)| {
            rig.desktop
                .emit_signal(None::<&str>, NOTIFIER_PATH, NOTIFIER, member, &body)
                .await
                .unwrap();
        };
        signal("ActionInvoked", (40, "stop")).await;
        signal("ActionInvoked", (41, "default")).await;
        signal("ActionInvoked", (41, "stop")).await;
        assert_eq!(rig.read().await, "stop\t7");

        // The end takes the place of the bar, and goes by itself.
        rig.write("end\t7\tdone\tCopying finished\tCopied 12 items")
            .await;
        assert_eq!(
            rig.asked(3).await[2],
            "notify DHD/dhd replacing 41: Copying finished | Copied 12 items |  | \
             desktop-entry=dhd | -1"
        );

        // One that was put away is left alone until it ends.
        rig.write(&JOB.replace("job\t7", "job\t8")).await;
        rig.asked(4).await;
        rig.desktop
            .emit_signal(
                None::<&str>,
                NOTIFIER_PATH,
                NOTIFIER,
                "NotificationClosed",
                &(41u32, 2u32),
            )
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        rig.write(&JOB.replace("job\t7", "job\t8")).await;
        rig.write("end\t8\tdone\tCopying finished\tCopied 12 items")
            .await;
        let asked = rig.asked(5).await;
        assert_eq!(asked.len(), 5, "{asked:?}");
        assert!(asked[4].starts_with("notify DHD/dhd replacing 0: Copying finished"));
    }
}
