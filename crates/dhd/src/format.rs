//! Human-readable sizes, dates and permissions.

use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, Local};

/// A length of time as a person would say it roughly: "40 s", "12 min",
/// "1 h 5 min".
pub fn duration(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        60..3600 => format!("{} min", seconds.div_ceil(60)),
        _ => {
            let minutes = seconds / 60;
            format!("{} h {} min", minutes / 60, minutes % 60)
        }
    }
}

pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KiB", "MiB", "GiB", "TiB", "PiB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

pub fn date(time: Option<SystemTime>) -> String {
    match time {
        Some(time) => DateTime::<Local>::from(time)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        None => "—".to_string(),
    }
}

/// `ls -l` style permissions, such as `drwxr-xr-x`.
pub fn permissions(mode: u32, is_dir: bool, is_symlink: bool) -> String {
    let mut text = String::with_capacity(10);
    text.push(if is_symlink {
        'l'
    } else if is_dir {
        'd'
    } else {
        '-'
    });
    for shift in [6, 3, 0] {
        let bits = (mode >> shift) & 0o7;
        text.push(if bits & 4 != 0 { 'r' } else { '-' });
        text.push(if bits & 2 != 0 { 'w' } else { '-' });
        text.push(if bits & 1 != 0 { 'x' } else { '-' });
    }
    text
}

/// A path for display, with the home directory shortened to `~`.
pub fn tilde(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

pub fn count(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(size(0), "0 B");
        assert_eq!(size(1023), "1023 B");
        assert_eq!(size(1024), "1.0 KiB");
        assert_eq!(size(1536), "1.5 KiB");
        assert_eq!(size(5 * 1024 * 1024 * 1024), "5.0 GiB");
    }

    #[test]
    fn permission_strings() {
        assert_eq!(permissions(0o755, true, false), "drwxr-xr-x");
        assert_eq!(permissions(0o644, false, false), "-rw-r--r--");
        assert_eq!(permissions(0o777, false, true), "lrwxrwxrwx");
    }

    #[test]
    fn tilde_shortens_the_home_directory() {
        let home = Some(Path::new("/home/sam"));
        assert_eq!(tilde(Path::new("/home/sam"), home), "~");
        assert_eq!(tilde(Path::new("/home/sam/Music"), home), "~/Music");
        assert_eq!(tilde(Path::new("/home/samantha"), home), "/home/samantha");
        assert_eq!(tilde(Path::new("/etc"), None), "/etc");
    }

    #[test]
    fn counts() {
        assert_eq!(count(1, "item"), "1 item");
        assert_eq!(count(3, "item"), "3 items");
    }
}
