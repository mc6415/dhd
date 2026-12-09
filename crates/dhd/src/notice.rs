//! A word from the desktop when something long has finished out of sight:
//! a notification, sent with `notify-send` (libnotify) to whatever shows
//! them. Like drives and servers, this goes through the desktop's own tool,
//! which keeps the file manager free of D-Bus.

use std::ffi::OsString;
use std::process::{Command, Stdio};

/// The command that shows a notification with this heading and this line
/// under it.
pub fn command(summary: &str, body: &str) -> Vec<OsString> {
    // Most of what shows notifications reads the second line as markup, so
    // a name with `<` or `&` in it is written the way markup spells them.
    let body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    [
        "notify-send",
        "--app-name=DHD",
        "--icon=dhd",
        // Which application this is, so that the desktop files it under
        // DHD's name and settings.
        "--hint=string:desktop-entry:dhd",
        // What follows is text, whatever it begins with.
        "--",
        summary,
        &body,
    ]
    .into_iter()
    .map(OsString::from)
    .collect()
}

/// Shows a notification, and waits for `notify-send` to have handed it
/// over. Where that is not installed, or nothing shows notifications,
/// nothing happens: the status bar says the same thing anyway.
#[cfg_attr(test, allow(dead_code))]
pub fn send(summary: &str, body: &str) {
    let words = command(summary, body);
    let _ = Command::new(&words[0])
        .args(&words[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_is_handed_to_notify_send_as_text() {
        let words = command("Copying finished", "Copied R&D <draft>.txt");
        let words: Vec<&str> = words.iter().map(|word| word.to_str().unwrap()).collect();
        assert_eq!(
            words,
            [
                "notify-send",
                "--app-name=DHD",
                "--icon=dhd",
                "--hint=string:desktop-entry:dhd",
                "--",
                "Copying finished",
                "Copied R&amp;D &lt;draft&gt;.txt",
            ]
        );
    }
}
