//! dhd-portal: lets other programs use DHD for their Open and Save dialogs.
//!
//! It is the file chooser part of an xdg-desktop-portal backend. The portal
//! calls it over D-Bus; it runs `dhd --pick` and passes the answer back.
//!
//! It is also everything else of DHD's that speaks D-Bus, each a way of
//! starting this one program: "Show in folder" for other programs
//! (`--file-manager`), and the desktop's view of what DHD is doing
//! (`--progress`).

mod ask;
mod files;
mod mime;
mod progress;
mod service;

use std::ffi::OsString;
use std::path::PathBuf;

const USAGE: &str = "\
Usage: dhd-portal [OPTIONS]

Serves org.freedesktop.impl.portal.FileChooser on the session bus, showing
each dialog with DHD. Normally started by D-Bus, not by hand.

Options:
      --file-manager   Serve org.freedesktop.FileManager1 instead: what other
                       programs call for \"Show in folder\"
      --progress       Serve nothing: show the operations written to standard
                       input in the desktop's own way (Plasma's job popup, or
                       a notification). Started by dhd itself
      --dhd <PROGRAM>  The dhd to run (default: $DHD_BIN, then the dhd
                       beside this program, then the one in PATH)
  -h, --help           Print help
  -V, --version        Print version";

/// The dhd this service shows dialogs with.
fn dhd_program(named: Option<OsString>) -> OsString {
    if let Some(named) = named.or_else(|| std::env::var_os("DHD_BIN")) {
        return named;
    }
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|folder| folder.join("dhd")))
        .filter(|dhd| dhd.is_file());
    beside.map_or_else(|| "dhd".into(), PathBuf::into_os_string)
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut named = None;
    let mut file_manager = false;
    let mut progress = false;
    let mut raw = std::env::args_os().skip(1);
    while let Some(argument) = raw.next() {
        match argument.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return;
            }
            Some("-V" | "--version") => {
                println!("dhd-portal {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            Some("--dhd") => named = raw.next(),
            Some("--file-manager") => file_manager = true,
            Some("--progress") => progress = true,
            _ => {
                eprintln!(
                    "dhd-portal: unknown option {}\n\n{USAGE}",
                    argument.to_string_lossy()
                );
                std::process::exit(2);
            }
        }
    }

    if progress {
        let connection = match zbus::Connection::session().await {
            Ok(connection) => connection,
            Err(error) => {
                eprintln!("dhd-portal: {error}");
                std::process::exit(1);
            }
        };
        let shower = progress::Shower::find(&connection).await;
        let input = tokio::io::BufReader::new(tokio::io::stdin());
        let shown = progress::run(connection, shower, input, tokio::io::stdout()).await;
        // Not by returning: a read of standard input that is still waiting
        // would keep the program from ending.
        std::process::exit(if shown.is_ok() { 0 } else { 1 });
    }

    let command = vec![dhd_program(named)];
    let builder = zbus::connection::Builder::session();
    let builder = if file_manager {
        builder
            .name(files::BUS_NAME)
            .serve_at(files::PATH, files::FileManager::new(command))
    } else {
        let chooser = service::FileChooser::new(command, mime::Mime::system());
        builder
            .name(service::BUS_NAME)
            .serve_at(service::PATH, chooser)
    };
    let connection = builder.build().await;
    match connection {
        // The connection answers calls for as long as it is held.
        Ok(_connection) => std::future::pending::<()>().await,
        Err(error) => {
            eprintln!("dhd-portal: {error}");
            std::process::exit(1);
        }
    }
}
