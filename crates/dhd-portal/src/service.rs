//! The D-Bus side: `org.freedesktop.impl.portal.FileChooser`, which
//! xdg-desktop-portal calls when a program asks for an Open or Save dialog.
//! Each call runs `dhd --pick` and answers with what was chosen there.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use tokio::process::Command;
use tokio::sync::Notify;
use zbus::{ObjectServer, OwnedObjectPath, OwnedVariant, Variant, interface};

use crate::ask::{self, Ask, Filter, Kind};
use crate::mime::Mime;

/// The name xdg-desktop-portal looks this service up by.
pub const BUS_NAME: &str = "org.freedesktop.impl.portal.desktop.dhd";
/// Where every portal backend serves its interfaces.
pub const PATH: &str = "/org/freedesktop/portal/desktop";

/// The portal's three answers.
const CHOSEN: u32 = 0;
const CANCELLED: u32 = 1;
const FAILED: u32 = 2;

type Options = HashMap<String, OwnedVariant>;
type Answer = (u32, HashMap<String, OwnedVariant>);

pub struct FileChooser {
    /// The program to run and any arguments that go before the request's.
    command: Vec<OsString>,
    mime: Mime,
    /// Where each asking program last chose something, to start there the
    /// next time it gives no folder.
    last: Mutex<HashMap<String, PathBuf>>,
}

/// The object the portal can close a dialog through while it is up.
struct Request {
    close: Arc<Notify>,
}

#[interface(name = "org.freedesktop.impl.portal.Request")]
impl Request {
    async fn close(&self) {
        self.close.notify_one();
    }
}

enum Outcome {
    Chosen(Vec<PathBuf>),
    Cancelled,
    Failed,
}

fn take<T: TryFrom<OwnedVariant>>(options: &mut Options, key: &str) -> Option<T> {
    options
        .remove(key)
        .and_then(|value| T::try_from(value).ok())
}

impl FileChooser {
    pub fn new(command: Vec<OsString>, mime: Mime) -> Self {
        Self {
            command,
            mime,
            last: Mutex::new(HashMap::new()),
        }
    }

    /// The folder to start in: the one asked for if it is there, else where
    /// this program chose last, else the home folder.
    fn start_folder(&self, app_id: &str, wanted: Option<PathBuf>) -> Option<PathBuf> {
        wanted
            .filter(|folder| folder.is_dir())
            .or_else(|| {
                let last = self.last.lock().unwrap().get(app_id).cloned();
                last.filter(|folder| folder.is_dir())
            })
            .or_else(dirs::home_dir)
    }

    /// Shows the dialog and waits for it. The portal can close it early
    /// through the request object at `handle`.
    async fn run(&self, server: &ObjectServer, handle: &OwnedObjectPath, ask: &Ask) -> Outcome {
        let Some((program, leading)) = self.command.split_first() else {
            return Outcome::Failed;
        };
        let close = Arc::new(Notify::new());
        let request = Request {
            close: close.clone(),
        };
        let registered = server.at(handle, request).await.is_ok();

        let spawned = Command::new(program)
            .args(leading)
            .args(ask.arguments(&self.mime))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            // Closing the request drops the wait below, which ends DHD.
            .kill_on_drop(true)
            .spawn();
        let outcome = match spawned {
            Ok(child) => tokio::select! {
                output = child.wait_with_output() => match output {
                    Ok(output) if output.status.success() => {
                        match ask::paths_from_output(&output.stdout) {
                            paths if paths.is_empty() => Outcome::Cancelled,
                            paths => Outcome::Chosen(paths),
                        }
                    }
                    Ok(output) if output.status.code() == Some(1) => Outcome::Cancelled,
                    Ok(output) => {
                        eprintln!("dhd-portal: dhd ended with {}", output.status);
                        Outcome::Failed
                    }
                    Err(error) => {
                        eprintln!("dhd-portal: waiting for dhd: {error}");
                        Outcome::Failed
                    }
                },
                _ = close.notified() => Outcome::Cancelled,
            },
            Err(error) => {
                eprintln!(
                    "dhd-portal: could not start {}: {error}",
                    program.to_string_lossy()
                );
                Outcome::Failed
            }
        };

        if registered {
            let _ = server.remove::<Request, _>(handle).await;
        }
        outcome
    }

    fn remember(&self, app_id: &str, chosen: &Path, is_folder: bool) {
        let folder = if is_folder {
            Some(chosen)
        } else {
            chosen.parent()
        };
        if let Some(folder) = folder {
            let mut last = self.last.lock().unwrap();
            last.insert(app_id.to_string(), folder.to_path_buf());
        }
    }

    fn answer(outcome: Outcome) -> Answer {
        let mut results = HashMap::new();
        let response = match outcome {
            Outcome::Chosen(paths) => {
                let uris: Vec<String> = paths.iter().map(|path| ask::uri(path)).collect();
                match OwnedVariant::try_from(Variant::from(uris)) {
                    Ok(uris) => {
                        results.insert("uris".to_string(), uris);
                        CHOSEN
                    }
                    Err(_) => FAILED,
                }
            }
            Outcome::Cancelled => CANCELLED,
            Outcome::Failed => FAILED,
        };
        (response, results)
    }
}

#[interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl FileChooser {
    #[allow(clippy::too_many_arguments)]
    async fn open_file(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        title: String,
        mut options: Options,
    ) -> Answer {
        let multiple = take::<bool>(&mut options, "multiple").unwrap_or(false);
        let directory = take::<bool>(&mut options, "directory").unwrap_or(false);
        let mut ask = Ask::new(
            match (directory, multiple) {
                (false, false) => Kind::File,
                (false, true) => Kind::Files,
                (true, false) => Kind::Folder,
                (true, true) => Kind::Folders,
            },
            &title,
        );
        ask.accept = take(&mut options, "accept_label");
        ask.filters = take::<Vec<Filter>>(&mut options, "filters").unwrap_or_default();
        ask.current_filter = take(&mut options, "current_filter");
        let wanted = take::<Vec<u8>>(&mut options, "current_folder")
            .and_then(|bytes| ask::path_from_bytes(&bytes));
        ask.folder = self.start_folder(&app_id, wanted);

        let outcome = self.run(server, &handle, &ask).await;
        if let Outcome::Chosen(paths) = &outcome
            && let Some(first) = paths.first()
        {
            self.remember(&app_id, first, false);
        }
        Self::answer(outcome)
    }

    #[allow(clippy::too_many_arguments)]
    async fn save_file(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        title: String,
        mut options: Options,
    ) -> Answer {
        let mut ask = Ask::new(Kind::Save, &title);
        ask.accept = take(&mut options, "accept_label");
        ask.filters = take::<Vec<Filter>>(&mut options, "filters").unwrap_or_default();
        ask.current_filter = take(&mut options, "current_filter");
        ask.name = take(&mut options, "current_name");
        let mut wanted = take::<Vec<u8>>(&mut options, "current_folder")
            .and_then(|bytes| ask::path_from_bytes(&bytes));
        // A file that is being saved again: start beside it, under its name.
        if let Some(file) = take::<Vec<u8>>(&mut options, "current_file")
            .and_then(|bytes| ask::path_from_bytes(&bytes))
        {
            if let Some(name) = file.file_name() {
                ask.name = Some(name.to_string_lossy().into_owned());
            }
            wanted = file.parent().map(Path::to_path_buf).or(wanted);
        }
        ask.folder = self.start_folder(&app_id, wanted);

        let outcome = self.run(server, &handle, &ask).await;
        if let Outcome::Chosen(paths) = &outcome
            && let Some(first) = paths.first()
        {
            self.remember(&app_id, first, false);
        }
        Self::answer(outcome)
    }

    /// Several files to be saved under names the program has decided: only
    /// the folder is chosen.
    #[allow(clippy::too_many_arguments)]
    async fn save_files(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        title: String,
        mut options: Options,
    ) -> Answer {
        let mut ask = Ask::new(Kind::Folder, &title);
        ask.accept = take(&mut options, "accept_label");
        let wanted = take::<Vec<u8>>(&mut options, "current_folder")
            .and_then(|bytes| ask::path_from_bytes(&bytes));
        ask.folder = self.start_folder(&app_id, wanted);
        let names: Vec<PathBuf> = take::<Vec<Vec<u8>>>(&mut options, "files")
            .unwrap_or_default()
            .iter()
            .filter_map(|bytes| {
                let bytes = bytes.split(|byte| *byte == 0).next()?;
                let name = String::from_utf8_lossy(bytes).into_owned();
                // Only the last part: a name, never a way out of the folder.
                Path::new(&name).file_name().map(PathBuf::from)
            })
            .collect();

        let outcome = match self.run(server, &handle, &ask).await {
            Outcome::Chosen(folders) => match folders.first() {
                Some(folder) => {
                    self.remember(&app_id, folder, true);
                    Outcome::Chosen(names.iter().map(|name| folder.join(name)).collect())
                }
                None => Outcome::Cancelled,
            },
            other => other,
        };
        Self::answer(outcome)
    }
}

#[cfg(test)]
mod tests;
