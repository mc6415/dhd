//! The helper that does one file operation as the administrator.
//!
//! DHD's window never runs as root. When something is refused for want of
//! permission and you say to do it as administrator, DHD starts this
//! program through polkit (`pkexec`), which asks for the password. It
//! reads the one operation from its input, does it, says on its output
//! what came of it, and ends. `dhd_core::elevated` has the whole of it,
//! and how the request is written.
//!
//! It takes no arguments, keeps nothing, and reads no configuration: all
//! it does is in the request, which is refused whole if any line of it is
//! not understood.

use std::process::ExitCode;

fn main() -> ExitCode {
    if std::env::args_os().len() > 1 {
        eprintln!(
            "dhd-root does one file operation for DHD as the administrator.\n\
             It is started by DHD through pkexec and takes no arguments."
        );
        return ExitCode::from(2);
    }
    if dhd_core::elevated::serve(std::io::stdin(), std::io::stdout()) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
