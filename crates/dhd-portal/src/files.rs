//! `org.freedesktop.FileManager1`: what browsers and other programs call for
//! "Show in folder". Each call opens DHD on the folders, or on the folders
//! the files are in with the files selected.

use std::ffi::OsString;
use std::path::PathBuf;

use tokio::process::Command;
use zbus::interface;

use crate::ask;

/// The name programs call the desktop's file manager by.
pub const BUS_NAME: &str = "org.freedesktop.FileManager1";
pub const PATH: &str = "/org/freedesktop/FileManager1";

pub struct FileManager {
    /// The program to run and any arguments that go before the paths.
    command: Vec<OsString>,
}

impl FileManager {
    pub fn new(command: Vec<OsString>) -> Self {
        Self { command }
    }

    /// Opens one DHD window with a tab for each path. DHD itself goes to a
    /// file's folder and puts the cursor on the file. `option` goes before
    /// the paths.
    fn show(&self, uris: &[String], option: Option<&str>) {
        let paths: Vec<PathBuf> = uris
            .iter()
            .filter_map(|uri| ask::path_from_uri(uri))
            .collect();
        let Some((program, before)) = self.command.split_first() else {
            return;
        };
        if paths.is_empty() {
            return;
        }
        let started = Command::new(program)
            .args(before)
            .args(option)
            .args(&paths)
            .spawn();
        match started {
            // Waited for so that it is not left a zombie when it ends.
            Ok(mut child) => {
                tokio::spawn(async move {
                    let _ = child.wait().await;
                });
            }
            Err(error) => eprintln!(
                "dhd-portal: could not start {}: {error}",
                program.to_string_lossy()
            ),
        }
    }
}

#[interface(name = "org.freedesktop.FileManager1")]
impl FileManager {
    async fn show_folders(&self, uris: Vec<String>, _startup_id: String) {
        self.show(&uris, None);
    }

    async fn show_items(&self, uris: Vec<String>, _startup_id: String) {
        self.show(&uris, None);
    }

    /// The items are shown with their properties open over them.
    async fn show_item_properties(&self, uris: Vec<String>, _startup_id: String) {
        self.show(&uris, Some("--properties"));
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    use zbus::{Guid, connection::Builder};

    use super::*;

    /// Records its arguments beside itself, in place of DHD.
    const SCRIPT: &str = r#"
for argument in "$@"; do printf '%s\n' "$argument"; done > "$0.args.part"
mv "$0.args.part" "$0.args"
"#;

    #[tokio::test]
    async fn show_in_folder_opens_dhd_on_the_items() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("dhd");
        fs::write(&script, SCRIPT).unwrap();
        let recorded = dir.path().join("dhd.args");
        let manager = FileManager::new(vec!["/bin/sh".into(), script.into()]);

        // A socket pair of the test's own, never the session bus.
        let (ours, theirs) = UnixStream::pair().unwrap();
        let service = Builder::unix_stream(ours)
            .server(Guid::generate())
            .p2p()
            .serve_at(PATH, manager);
        let client = Builder::unix_stream(theirs).p2p();
        let (_service, client) = tokio::try_join!(service.build(), client.build()).unwrap();

        let call = async |method: &str, uris: &[&str]| {
            let _ = fs::remove_file(&recorded);
            client
                .call_method(None::<&str>, PATH, Some(BUS_NAME), method, &(uris, "id"))
                .await
                .unwrap();
        };
        let arguments = async || {
            for _ in 0..200 {
                if let Ok(text) = fs::read_to_string(&recorded) {
                    return text.lines().map(str::to_string).collect::<Vec<_>>();
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("the stand-in for dhd was not run");
        };

        call(
            "ShowItems",
            &[
                "file:///home/me/Downloads/a%20file.pdf",
                "file://localhost/tmp/b",
                "sftp://host/elsewhere",
            ],
        )
        .await;
        assert_eq!(
            arguments().await,
            ["/home/me/Downloads/a file.pdf", "/tmp/b"]
        );

        call("ShowFolders", &["file:///home/me/Music"]).await;
        assert_eq!(arguments().await, ["/home/me/Music"]);
        call("ShowItemProperties", &["file:///etc/hosts"]).await;
        assert_eq!(arguments().await, ["--properties", "/etc/hosts"]);

        // Nothing DHD can show: nothing is started.
        call("ShowItems", &["https://example.org/x"]).await;
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert!(!recorded.exists());
    }
}
