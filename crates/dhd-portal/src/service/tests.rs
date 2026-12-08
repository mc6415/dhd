//! The service called the way xdg-desktop-portal calls it, over a socket
//! pair of the test's own: the session bus is never touched. A small shell
//! script stands in for DHD, so no window opens.

use std::collections::HashMap;
use std::fs;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use zbus::{Connection, Guid, ObjectPath, OwnedVariant, Variant, connection::Builder};

use super::*;

const INTERFACE: &str = "org.freedesktop.impl.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.impl.portal.Request";

/// Records its arguments beside itself, then prints `<script>.out` and ends
/// with the code in `<script>.code`; or sleeps if `<script>.wait` is there.
const SCRIPT: &str = r#"
for argument in "$@"; do printf '%s\n' "$argument"; done > "$0.args"
if [ -e "$0.wait" ]; then : > "$0.started"; exec sleep 30; fi
[ -e "$0.out" ] && cat "$0.out"
[ -e "$0.code" ] && exit "$(cat "$0.code")"
exit 0
"#;

struct Fixture {
    dir: tempfile::TempDir,
    client: Connection,
    _service: Connection,
}

impl Fixture {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("dhd");
        fs::write(&script, SCRIPT).unwrap();
        let mime = Mime::parse("50:image/png:*.png\n");
        let chooser = FileChooser::new(vec!["/bin/sh".into(), script.into()], mime);

        let (ours, theirs) = UnixStream::pair().unwrap();
        let service = Builder::unix_stream(ours)
            .server(Guid::generate())
            .p2p()
            .serve_at(PATH, chooser);
        let client = Builder::unix_stream(theirs).p2p();
        let (service, client) = tokio::try_join!(service.build(), client.build()).unwrap();
        Self {
            dir,
            client,
            _service: service,
        }
    }

    fn file(&self, ending: &str) -> std::path::PathBuf {
        self.dir.path().join(format!("dhd{ending}"))
    }

    /// What the stand-in prints, and the code it ends with.
    fn will_answer(&self, output: &[u8], code: i32) {
        fs::write(self.file(".out"), output).unwrap();
        fs::write(self.file(".code"), code.to_string()).unwrap();
    }

    fn arguments(&self) -> Vec<String> {
        let text = fs::read_to_string(self.file(".args")).unwrap();
        text.lines().map(str::to_string).collect()
    }

    async fn call(
        &self,
        method: &str,
        handle: &str,
        app: &str,
        title: &str,
        options: HashMap<&str, Variant<'_>>,
    ) -> (u32, Vec<String>) {
        let handle = ObjectPath::try_from(handle).unwrap();
        let reply = self
            .client
            .call_method(
                None::<&str>,
                PATH,
                Some(INTERFACE),
                method,
                &(handle, app, "wayland:parent", title, options),
            )
            .await
            .unwrap();
        let (response, mut results): (u32, HashMap<String, OwnedVariant>) =
            reply.body().deserialize().unwrap();
        let uris = results
            .remove("uris")
            .map(|uris| Vec::<String>::try_from(uris).unwrap())
            .unwrap_or_default();
        assert!(results.is_empty(), "only uris are answered: {results:?}");
        (response, uris)
    }
}

fn folder_bytes(path: &Path) -> Variant<'static> {
    let mut bytes = path.to_string_lossy().into_owned().into_bytes();
    bytes.push(0);
    Variant::from(bytes)
}

#[tokio::test]
async fn files_are_opened() {
    let fixture = Fixture::new().await;
    fixture.will_answer(b"/srv/a b.png\0/srv/c.png\0", 0);

    let filters: Vec<Filter> = vec![
        (
            "Images".into(),
            vec![(1, "image/png".into()), (0, "*.webp".into())],
        ),
        ("All".into(), vec![(0, "*".into())]),
    ];
    let mut options = HashMap::new();
    options.insert("multiple", Variant::from(true));
    options.insert("accept_label", Variant::from("_Attach"));
    options.insert("filters", Variant::from(filters.clone()));
    options.insert("current_filter", Variant::from(filters[1].clone()));
    options.insert("current_folder", folder_bytes(fixture.dir.path()));
    options.insert("modal", Variant::from(true));
    let handle = "/org/freedesktop/portal/desktop/request/1_1/t1";
    let (response, uris) = fixture
        .call("OpenFile", handle, "org.example.App", "Attach", options)
        .await;

    assert_eq!(response, 0);
    assert_eq!(uris, ["file:///srv/a%20b.png", "file:///srv/c.png"]);
    assert_eq!(
        fixture.arguments(),
        [
            "--pick",
            "files",
            "--print0",
            "--title",
            "Attach",
            "--accept",
            "Attach",
            "--filter",
            "Images:*.png,*.webp",
            "--filter",
            "All:*",
            "--filter-index",
            "1",
            &fixture.dir.path().to_string_lossy(),
        ]
    );
}

#[tokio::test]
async fn folders_are_chosen_and_the_last_place_is_remembered() {
    let fixture = Fixture::new().await;
    let inner = fixture.dir.path().join("inner");
    fs::create_dir(&inner).unwrap();
    let mut answer = inner
        .join("report.txt")
        .to_string_lossy()
        .into_owned()
        .into_bytes();
    answer.push(0);
    fixture.will_answer(&answer, 0);

    // No folder given and nothing chosen before: the home folder.
    let mut options = HashMap::new();
    options.insert("directory", Variant::from(true));
    let handle = "/org/freedesktop/portal/desktop/request/1_1/t2";
    let (response, _) = fixture
        .call("OpenFile", handle, "org.example.App", "", options)
        .await;
    assert_eq!(response, 0);
    let arguments = fixture.arguments();
    assert_eq!(arguments[..3], ["--pick", "folder", "--print0"]);
    let home = dirs::home_dir().unwrap();
    assert_eq!(arguments[3..], [home.to_string_lossy()]);

    // The same program asks again: it starts where it chose last. A folder
    // that is not there is not started in.
    let mut options = HashMap::new();
    options.insert("current_folder", folder_bytes(Path::new("/no/such/folder")));
    fixture
        .call("OpenFile", handle, "org.example.App", "", options)
        .await;
    assert_eq!(
        fixture.arguments().last().unwrap(),
        &inner.to_string_lossy()
    );

    // Another program does not.
    fixture
        .call("OpenFile", handle, "org.example.Other", "", HashMap::new())
        .await;
    assert_eq!(fixture.arguments().last().unwrap(), &home.to_string_lossy());
}

#[tokio::test]
async fn a_file_is_saved_under_a_name() {
    let fixture = Fixture::new().await;
    fixture.will_answer(b"/srv/out/draft.txt\0", 0);

    let mut options = HashMap::new();
    options.insert("current_name", Variant::from("draft.txt"));
    options.insert("current_folder", folder_bytes(fixture.dir.path()));
    let handle = "/org/freedesktop/portal/desktop/request/1_1/t3";
    let (response, uris) = fixture
        .call("SaveFile", handle, "", "Save as", options)
        .await;
    assert_eq!(
        (response, uris),
        (0, vec!["file:///srv/out/draft.txt".to_string()])
    );
    let folder = fixture.dir.path().to_string_lossy().into_owned();
    assert_eq!(
        fixture.arguments(),
        [
            "--pick",
            "save",
            "--print0",
            "--title",
            "Save as",
            "--name",
            "draft.txt",
            &folder
        ]
    );

    // A file being saved again is offered beside itself.
    let existing = fixture.dir.path().join("old name.txt");
    let mut options = HashMap::new();
    options.insert("current_file", folder_bytes(&existing));
    options.insert("current_name", Variant::from("ignored.txt"));
    fixture.call("SaveFile", handle, "", "", options).await;
    assert_eq!(
        fixture.arguments(),
        [
            "--pick",
            "save",
            "--print0",
            "--name",
            "old name.txt",
            &folder
        ]
    );
}

#[tokio::test]
async fn several_files_are_saved_into_one_folder() {
    let fixture = Fixture::new().await;
    fixture.will_answer(b"/srv/out\0", 0);

    let names: Vec<Vec<u8>> = vec![b"a.txt\0".to_vec(), b"../../b c.txt\0".to_vec()];
    let mut options = HashMap::new();
    options.insert("files", Variant::from(names));
    let handle = "/org/freedesktop/portal/desktop/request/1_1/t4";
    let (response, uris) = fixture
        .call("SaveFiles", handle, "", "Export", options)
        .await;
    assert_eq!(response, 0);
    assert_eq!(uris, ["file:///srv/out/a.txt", "file:///srv/out/b%20c.txt"]);
    assert_eq!(
        fixture.arguments()[..5],
        ["--pick", "folder", "--print0", "--title", "Export"]
    );
}

#[tokio::test]
async fn giving_up_and_going_wrong_are_told_apart() {
    let fixture = Fixture::new().await;
    let handle = "/org/freedesktop/portal/desktop/request/1_1/t5";
    let none = HashMap::new;

    fixture.will_answer(b"", 1);
    assert_eq!(
        fixture.call("OpenFile", handle, "", "", none()).await,
        (1, vec![])
    );
    // Nothing printed is nothing chosen, whatever the code.
    fixture.will_answer(b"", 0);
    assert_eq!(
        fixture.call("OpenFile", handle, "", "", none()).await,
        (1, vec![])
    );
    fixture.will_answer(b"/srv/x\0", 2);
    assert_eq!(
        fixture.call("SaveFile", handle, "", "", none()).await,
        (2, vec![])
    );

    // Options of the wrong type are passed over, not fatal.
    fixture.will_answer(b"/srv/x\0", 0);
    let mut options = HashMap::new();
    options.insert("multiple", Variant::from("yes"));
    options.insert("filters", Variant::from(7u32));
    let (response, uris) = fixture.call("OpenFile", handle, "", "", options).await;
    assert_eq!((response, uris), (0, vec!["file:///srv/x".to_string()]));
    assert_eq!(fixture.arguments()[..2], ["--pick", "file"]);
}

#[tokio::test]
async fn a_dhd_that_cannot_be_started_is_a_failure() {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let chooser = FileChooser::new(vec!["/no/such/dhd".into()], Mime::default());
    let service = Builder::unix_stream(ours)
        .server(Guid::generate())
        .p2p()
        .serve_at(PATH, chooser);
    let (_service, client) =
        tokio::try_join!(service.build(), Builder::unix_stream(theirs).p2p().build()).unwrap();
    let handle = ObjectPath::try_from("/org/freedesktop/portal/desktop/request/1_1/t6").unwrap();
    let options: HashMap<&str, Variant<'_>> = HashMap::new();
    let reply = client
        .call_method(
            None::<&str>,
            PATH,
            Some(INTERFACE),
            "OpenFile",
            &(handle, "", "", "", options),
        )
        .await
        .unwrap();
    let (response, results): (u32, HashMap<String, OwnedVariant>) =
        reply.body().deserialize().unwrap();
    assert_eq!(response, 2);
    assert!(results.is_empty());
}

#[tokio::test]
async fn the_portal_can_close_a_dialog_that_is_up() {
    let fixture = Fixture::new().await;
    fs::write(fixture.file(".wait"), "").unwrap();
    let handle = "/org/freedesktop/portal/desktop/request/1_1/t7";

    let started = fixture.file(".started");
    let close = async {
        // Wait until the stand-in is running, then close it as the portal
        // does when the asking program goes away.
        for _ in 0..500 {
            if started.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(started.exists(), "the stand-in never started");
        fixture
            .client
            .call_method(None::<&str>, handle, Some(REQUEST), "Close", &())
            .await
            .unwrap();
    };
    let call = fixture.call("OpenFile", handle, "", "", HashMap::new());
    let ((response, uris), ()) =
        tokio::time::timeout(Duration::from_secs(20), async { tokio::join!(call, close) })
            .await
            .expect("closing ends the call long before the stand-in would");
    assert_eq!((response, uris), (1, vec![]));

    // The request object is gone once the call is answered.
    let again = fixture
        .client
        .call_method(None::<&str>, handle, Some(REQUEST), "Close", &())
        .await;
    assert!(again.is_err());
}
